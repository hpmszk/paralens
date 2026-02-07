//! Runners to check enrichment by wallet address or by transaction hash.
//!
//! Use from the binary: call either `check_by_wallet` or `check_by_txn` to fetch,
//! enrich, and pretty-print results.

use crate::dag::{build_dag, is_flash_loan_heuristic, Node};
use crate::enrich::{enrich_batch, group_logs_by_tx, group_traces_by_tx, EnrichedTx};
use crate::format::pretty_json;
use crate::infura;
use crate::wallet_query::{
    traces_for_block_range_query, transaction_by_hash_query, wallet_enrichment_query,
};
use hypersync_client::format::Hex;
use hypersync_client::simple_types::Transaction;
use hypersync_client::{Client, StreamConfig};
use std::collections::HashMap;

/// Fills `trace_by_tx` from the traces endpoint when possible, then Infura fallback.
#[allow(dead_code)]
async fn fill_traces_from_traces_client_or_infura(
    traces_client: Option<&Client>,
    transactions: &[Vec<Transaction>],
    trace_by_tx: &mut HashMap<Vec<u8>, Vec<hypersync_client::simple_types::Trace>>,
) -> anyhow::Result<()> {
    let tx_hashes: Vec<Vec<u8>> = transactions
        .iter()
        .flat_map(|b| b.iter())
        .filter_map(|tx| tx.hash.as_ref().map(|h| h.as_ref().to_vec()))
        .collect();
    let block_numbers: Vec<u64> = transactions
        .iter()
        .flat_map(|b| b.iter())
        .filter_map(|tx| tx.block_number.map(u64::from))
        .collect();

    if let (Some(client), Some(&from_block)) = (traces_client, block_numbers.iter().min()) {
        let to_block_excl = block_numbers.iter().max().map(|&m| m + 1).unwrap_or(from_block + 1);
        if let Ok(traces_query) = traces_for_block_range_query(from_block, to_block_excl) {
            if let Ok(traces_res) = client.get(&traces_query).await {
                let from_traces = group_traces_by_tx(&traces_res.data.traces);
                for key in &tx_hashes {
                    if trace_by_tx.get(key).map(|v| v.is_empty()).unwrap_or(true) {
                        if let Some(traces) = from_traces.get(key) {
                            trace_by_tx.insert(key.clone(), traces.clone());
                        }
                    }
                }
            }
        }
    }

    if let Ok(api_key) = std::env::var("INFURA_API_KEY") {
        let _ = infura::fill_traces_from_infura(&api_key, &tx_hashes, trace_by_tx).await;
    }
    Ok(())
}

fn print_enriched(e: &EnrichedTx) {
    let hash = e
        .tx
        .hash
        .as_ref()
        .map(|h| h.encode_hex())
        .unwrap_or_else(|| "?".to_string());
    let classes = serde_json::to_value(&e.classes).unwrap_or(serde_json::Value::Array(vec![]));
    let json = serde_json::json!({ "hash": hash, "classes": classes });
    if let Ok(s) = pretty_json(&json) {
        print!("{s}");
    } else {
        println!("{}", serde_json::to_string(&json).unwrap());
    }
}

/// Fetches all transactions for the given wallet (from or to), enriches each with CBCs,
/// and prints them (pretty JSON). Use this to verify logic over a wallet's activity.
///
/// If `traces_client` is provided and the main response has no traces, traces are fetched
/// from the traces endpoint for the batch's block range. Infura is used as fallback when
/// `INFURA_API_KEY` is set and traces are still missing.
pub async fn check_by_wallet(
    client: &Client,
    _traces_client: Option<&Client>,
    wallet_address: &str,
    from_block: u64,
) -> anyhow::Result<()> {
    let addresses = vec![wallet_address.to_string()];
    let query = wallet_enrichment_query(addresses, from_block)?;
    let mut receiver = client.stream(query, StreamConfig::default()).await?;
    let mut total = 0usize;

    while let Some(res) = receiver.recv().await {
        let res = res?;
        let log_by_tx = group_logs_by_tx(&res.data.logs);
        let trace_by_tx = group_traces_by_tx(&res.data.traces);
        // fill_traces_from_traces_client_or_infura(traces_client, &res.data.transactions, &mut trace_by_tx).await?;
        let enriched = enrich_batch(&res.data.transactions, &log_by_tx, &trace_by_tx);
        for e in enriched {
            print_enriched(&e);
            total += 1;
        }
        eprintln!("scanned up to block {} (enriched {} txs so far)", res.next_block, total);
    }

    eprintln!("Done. Total enriched transactions: {}", total);
    Ok(())
}

/// Fetches a single transaction by hash, enriches it with CBCs, and prints (pretty JSON).
/// Use this to verify logic on one specific tx.
///
/// If `traces_client` is provided and the main response has no traces, traces are fetched
/// from the traces endpoint for that tx's block. Infura is used as fallback when
/// `INFURA_API_KEY` is set and traces are still missing.
pub async fn check_by_txn(
    client: &Client,
    tx_hash: &str,
) -> anyhow::Result<()> {
    let query = transaction_by_hash_query(tx_hash)?;
    let res = client.get(&query).await?;

    let log_by_tx = group_logs_by_tx(&res.data.logs);
    let trace_by_tx = group_traces_by_tx(&res.data.traces);
    // fill_traces_from_traces_client_or_infura(traces_client, &res.data.transactions, &mut trace_by_tx).await?;
    let enriched = enrich_batch(&res.data.transactions, &log_by_tx, &trace_by_tx);
    dbg!(&trace_by_tx);
    if let Some(e) = enriched.into_iter().next() {
        print_enriched(&e);
        Ok(())
    } else {
        anyhow::bail!("no transaction found for hash {}", tx_hash)
    }
}

/// Fetches a single transaction by hash, builds its flow DAG, and checks flash-loan heuristic
/// for every node (and highlights tx.from). Prints edge count, node count, and per-node results.
pub async fn check_dag_and_flash_loan(client: &Client, tx_hash: &str) -> anyhow::Result<()> {
    let query = transaction_by_hash_query(tx_hash)?;
    let res = client.get(&query).await?;

    let log_by_tx = group_logs_by_tx(&res.data.logs);
    let trace_by_tx = group_traces_by_tx(&res.data.traces);

    let tx = res
        .data
        .transactions
        .into_iter()
        .next()
        .and_then(|batch| batch.into_iter().next())
        .ok_or_else(|| anyhow::anyhow!("no transaction found for hash {}", tx_hash))?;

    let key = tx.hash.as_ref().map(|h| h.as_ref().to_vec()).unwrap_or_default();
    let logs = log_by_tx.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);
    let traces = trace_by_tx.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);

    let dag = build_dag(&tx, logs, traces);

    // Write visualization files (DOT for Graphviz, HTML for browser)
    let dot_path = "dag.dot";
    let html_path = "dag.html";
    if let Err(e) = std::fs::write(dot_path, dag.to_dot()) {
        eprintln!("  warning: could not write {}: {}", dot_path, e);
    } else {
        println!("  wrote {} (e.g. dot -Tpng -o dag.png {})", dot_path, dot_path);
    }
    if let Err(e) = std::fs::write(html_path, dag.to_html(&format!("DAG: {}", tx_hash))) {
        eprintln!("  warning: could not write {}: {}", html_path, e);
    } else {
        println!("  wrote {} (open in browser to view)", html_path);
    }

    println!();
    println!("DAG for tx {}", tx_hash);
    println!("  edges: {}", dag.edges.len());
    println!("  nodes: {}", dag.nodes().len());
    println!();

    let tx_from = tx.from.as_ref().map(|a| {
        let mut buf = [0u8; 20];
        buf.copy_from_slice(a.as_ref());
        Node(buf)
    });

    for node in dag.nodes() {
        let addr_hex = format!("0x{}", hex::encode(node.0));
        let is_origin = tx_from == Some(node);
        let flash = is_flash_loan_heuristic(&dag, node);
        println!(
            "  {} {} (flash_loan_heuristic={})",
            addr_hex,
            if is_origin { "<-- tx.from" } else { "" },
            flash
        );
    }

    Ok(())
}
