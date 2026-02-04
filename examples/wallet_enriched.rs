//! Example: stream transactions for a wallet and print each enriched with CBCs.
//!
//! Usage:
//!   ENVIO_API_TOKEN=... cargo run --example wallet_enriched
//!   WALLET_ADDRESSES=0x...,0x... FROM_BLOCK=19000000 cargo run --example wallet_enriched

use hypersync_client::format::Hex;
use hypersync_client::{Client, StreamConfig};
use paralens::enrich::{enrich_batch, group_logs_by_tx, group_traces_by_tx, EnrichedTx};
use paralens::wallet_query::wallet_enrichment_query;
use std::env;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let addresses: Vec<String> = env::var("WALLET_ADDRESSES")
        .unwrap_or_else(|_| {
            "0xD1a923D70510814EaE7695A76326201cA06d080F".to_string()
        })
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let from_block: u64 = env::var("FROM_BLOCK")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let query = wallet_enrichment_query(addresses, from_block)?;
    let client = Client::builder()
        .url("https://eth.hypersync.xyz")
        .api_token(env::var("ENVIO_API_TOKEN")?)
        .build()?;

    let mut receiver = client.stream(query, StreamConfig::default()).await?;
    let mut total = 0usize;

    while let Some(res) = receiver.recv().await {
        let res = res?;
        let log_by_tx = group_logs_by_tx(&res.data.logs);
        let trace_by_tx = group_traces_by_tx(&res.data.traces);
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

fn print_enriched(e: &EnrichedTx) {
    let hash = e
        .tx
        .hash
        .as_ref()
        .map(|h| h.encode_hex())
        .unwrap_or_else(|| "?".to_string());
    let classes = serde_json::to_value(&e.classes).unwrap_or(serde_json::Value::Array(vec![]));
    let json = serde_json::json!({ "hash": hash, "classes": classes });
    if let Ok(s) = paralens::pretty_json(&json) {
        print!("{s}");
    } else {
        println!("{}", serde_json::to_string(&json).unwrap());
    }
}
