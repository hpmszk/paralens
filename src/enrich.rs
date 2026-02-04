//! Pipeline: stream → group by tx → derive → classify → EnrichedTx.

use crate::cbc::{classify, ClassifiedCbc};
use crate::derived::compute_derived;
use hypersync_client::simple_types::{Log, Trace, Transaction};
use std::collections::HashMap;

/// A transaction plus its matching canonical behavior classes, each with a proof.
#[derive(Debug, Clone)]
pub struct EnrichedTx {
    pub tx: Transaction,
    pub classes: Vec<ClassifiedCbc>,
}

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

/// Enriches a single transaction with its logs and traces: computes derived state and classifies.
pub fn enrich_one(
    tx: &Transaction,
    logs: &[Log],
    traces: &[Trace],
) -> EnrichedTx {
    let derived = compute_derived(tx, logs, traces);
    let classes = classify(tx, &derived);
    EnrichedTx {
        tx: tx.clone(),
        classes,
    }
}

/// Enriches a batch of transactions using pre-grouped logs and traces.
/// Expects `log_by_tx` and `trace_by_tx` to be keyed by transaction hash (e.g. from `group_logs_by_tx`).
pub fn enrich_batch(
    tx_batches: &[Vec<Transaction>],
    log_by_tx: &HashMap<Vec<u8>, Vec<Log>>,
    trace_by_tx: &HashMap<Vec<u8>, Vec<Trace>>,
) -> Vec<EnrichedTx> {
    let mut out = Vec::new();
    for batch in tx_batches {
        for tx in batch {
            let key = tx.hash.as_ref().map(|h| h.as_ref().to_vec()).unwrap_or_default();
            let logs = log_by_tx.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);
            let traces = trace_by_tx.get(&key).map(|v| v.as_slice()).unwrap_or(&[]);
            out.push(enrich_one(tx, logs, traces));
        }
    }
    out
}
