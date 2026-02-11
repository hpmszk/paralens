//! Runners to check enrichment by wallet address or by transaction hash.
//!
//! Use from the binary: call either `check_by_wallet` or `check_by_txn` to fetch,
//! enrich, and pretty-print results.

use std::collections::HashMap;

use crate::dag::{build_dag, is_flash_loan_heuristic, Node};
use crate::dag_ts::{compute_delta, example_dag};
use crate::wallet_query::{ transaction_by_hash_query};
use hypersync_client::simple_types::{Log, Trace};
use hypersync_client::{Client};

/// Groups logs by transaction hash. Returns map from tx hash (as bytes) to list of logs.
pub fn group_logs_by_tx(log_batches: &[Vec<Log>]) -> HashMap<Vec<u8>, Vec<Log>> {
    let mut by_tx: HashMap<Vec<u8>, Vec<Log>> = HashMap::new();
    for batch in log_batches {
        for log in batch {
            if let Some(ref h) = log.transaction_hash {
                let key = h.as_ref().to_vec();
                by_tx.entry(key).or_default().push(log.clone());
            }
        }
    }
    by_tx
}

/// Groups traces by transaction hash.
pub fn group_traces_by_tx(trace_batches: &[Vec<Trace>]) -> HashMap<Vec<u8>, Vec<Trace>> {
    let mut by_tx: HashMap<Vec<u8>, Vec<Trace>> = HashMap::new();
    for batch in trace_batches {
        for trace in batch {
            if let Some(ref h) = trace.transaction_hash {
                let key = h.as_ref().to_vec();
                by_tx.entry(key).or_default().push(trace.clone());
            }
        }
    }
    by_tx
}



pub async fn test_function(client:&Client,tx_hash:&str)->anyhow::Result<()>{
   let query = transaction_by_hash_query(tx_hash)?;
   let res = client.get(&query).await?;
   
   let tx = res.data.transactions.into_iter().next().and_then(|batch| batch.into_iter().next()).ok_or_else(|| anyhow::anyhow!("no transaction found for hash {tx_hash}"))?;
   let log_by_tx = group_logs_by_tx(&res.data.logs);
   let trace_by_tx = group_traces_by_tx(&res.data.traces);

   let key = tx.hash.as_ref().map(|h| h.as_ref().to_vec()).unwrap_or_default();
   let logs = log_by_tx.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);
   let traces = trace_by_tx.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);

   let dag = build_dag(&tx, logs, traces);

   for node in dag.nodes() {
    let fl = is_flash_loan_heuristic(&dag,node);
    // dbg!(fl);
   }
   Ok(())

}

pub fn cp() {
    let edges = example_dag();
    let history = compute_delta(&edges);

    for (node, steps) in history {
        println!("History for {}:", node.address);
        for step in steps {
            println!("  t={} delta={:.2} balance={:.2}", step.timestamp, step.delta, step.balance_after);
        }
    }
}
