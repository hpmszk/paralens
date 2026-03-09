//! HyperSync → engine bridge: extract one transaction and convert to `RawTransaction`.

use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use hypersync_client::QueryResponse;

use crate::engine::{
    raw_transaction_from_hypersync, BoundaryError, RawTransaction as EngineRawTransaction,
};

/// Normalize tx hash for comparison: lowercase, 0x prefix.
fn normalize_hash(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.starts_with("0x") {
        s
    } else {
        format!("0x{s}")
    }
}

/// Collect all transaction hashes from a wallet (or multi-tx) query response.
/// Use with `wallet_enrichment_query`; then for each hash call `bundle_from_response(response, &hash)`.
pub fn transaction_hashes_from_response(response: &QueryResponse) -> Vec<String> {
    response
        .data
        .transactions
        .iter()
        .flatten()
        .filter_map(|t| t.hash.as_ref().map(|h| normalize_hash(&h.to_string())))
        .collect()
}

/// Extract one transaction bundle from a HyperSync query response by transaction hash.
///
/// Flattens batched blocks/transactions/logs/traces, finds the matching transaction,
/// its block (by block_number), and all logs/traces with that transaction_hash.
/// Returns `None` if the transaction is not found or block is missing.
pub fn bundle_from_response(response: &QueryResponse, tx_hash: &str) -> Option<HypersyncTxBundle> {
    let want = normalize_hash(tx_hash);
    let blocks: Vec<Block> = response.data.blocks.iter().flatten().cloned().collect();
    let transactions: Vec<Transaction> = response
        .data
        .transactions
        .iter()
        .flatten()
        .cloned()
        .collect();
    let all_logs: Vec<Log> = response.data.logs.iter().flatten().cloned().collect();
    let all_traces: Vec<Trace> = response.data.traces.iter().flatten().cloned().collect();
    let tx = transactions
        .into_iter()
        .find(|t| t.hash.as_ref().map(|h| normalize_hash(&h.to_string())) == Some(want.clone()))?;
    let block_number = tx.block_number.as_ref().map(|n| u64::from(*n))?;
    let block = blocks
        .into_iter()
        .find(|b| b.number.as_ref().map(|n| u64::from(*n)) == Some(block_number))?;
    let logs: Vec<Log> = all_logs
        .into_iter()
        .filter(|l| {
            l.transaction_hash
                .as_ref()
                .map(|h| normalize_hash(&h.to_string()))
                == Some(want.clone())
        })
        .collect();
    let traces: Vec<Trace> = all_traces
        .into_iter()
        .filter(|t| {
            t.transaction_hash
                .as_ref()
                .map(|h| normalize_hash(&h.to_string()))
                == Some(want.clone())
        })
        .collect();
    Some(HypersyncTxBundle {
        block,
        transaction: tx,
        logs,
        traces,
    })
}

#[derive(Debug, Clone)]
pub struct HypersyncTxBundle {
    pub block: Block,
    pub transaction: Transaction,
    pub logs: Vec<Log>,
    pub traces: Vec<Trace>,
}

/// Convert a `HypersyncTxBundle` into an engine `RawTransaction`.
pub fn raw_transaction_from_bundle(
    bundle: &HypersyncTxBundle,
) -> Result<EngineRawTransaction, BoundaryError> {
    let block_number = bundle.block.number.unwrap_or_default();
    let tx_index = bundle
        .transaction
        .transaction_index
        .as_ref()
        .map(|idx| {
            let v: u64 = (*idx).into();
            v.min(u32::MAX as u64) as u32
        })
        .unwrap_or(0);
    raw_transaction_from_hypersync(
        block_number,
        tx_index,
        &bundle.transaction,
        &bundle.logs,
        &bundle.traces,
    )
}
