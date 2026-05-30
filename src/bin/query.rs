//! HyperSync query builders for wallet and transaction enrichment.

#![allow(dead_code)]

use hypersync_client::net_types::{
    block::BlockField,
    log::LogField,
    query::{JoinMode, Query},
    trace::TraceField,
    transaction::TransactionField,
    TraceFilter, TransactionFilter,
};

/// Lightweight wallet tx index: hash + block metadata only (no logs/traces join).
///
/// Use with [`Client::stream`](hypersync_client::Client::stream) for wallet listing;
/// per-tx enrichment is fetched separately during classification.
pub fn wallet_index_query(
    addresses: Vec<String>,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Query> {
    let from_filter = TransactionFilter::all().and_from(addresses.clone())?;
    let to_filter = TransactionFilter::all().and_to(addresses)?;
    let mut query = Query::new()
        .from_block(from_block)
        .where_transactions(from_filter.or(to_filter))
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::BlockNumber,
            TransactionField::TransactionIndex,
        ]);
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    Ok(query)
}

/// Row counts in one streamed HyperSync chunk.
#[derive(Debug, Clone, Copy, Default)]
pub struct HyperSyncChunkStats {
    pub blocks: usize,
    pub txs: usize,
    pub logs: usize,
    pub traces: usize,
}

pub fn hypersync_chunk_stats(response: &hypersync_client::QueryResponse) -> HyperSyncChunkStats {
    HyperSyncChunkStats {
        blocks: response.data.blocks.iter().map(|b| b.len()).sum(),
        txs: response.data.transactions.iter().map(|b| b.len()).sum(),
        logs: response.data.logs.iter().map(|b| b.len()).sum(),
        traces: response.data.traces.iter().map(|b| b.len()).sum(),
    }
}

/// Number of unique transaction hashes in a flat wallet ref list.
pub fn unique_wallet_transaction_count(txs: &[WalletTxRef]) -> usize {
    use std::collections::HashMap;

    let mut best: HashMap<&str, (u64, u32)> = HashMap::new();
    for tx in txs {
        best.entry(tx.hash.as_str())
            .and_modify(|existing| {
                if (tx.block_number, tx.tx_index) > *existing {
                    *existing = (tx.block_number, tx.tx_index);
                }
            })
            .or_insert((tx.block_number, tx.tx_index));
    }
    best.len()
}

/// Builds a query that returns only wallet transactions and their logs/traces.
///
/// Filter: transactions where `from` or `to` is in `addresses`.
/// Uses the same field selection as `transaction_by_hash_query` so responses work with the full pipeline (L2→L5).
/// * `to_block_excl`: if `Some(n)`, query is limited to `[from_block, n)` (exclusive); if `None`, no upper bound.
pub fn wallet_enrichment_query(
    addresses: Vec<String>,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Query> {
    let from_filter = TransactionFilter::all().and_from(addresses.clone())?;
    let to_filter = TransactionFilter::all().and_to(addresses)?;
    let mut query = Query::new()
        .from_block(from_block)
        .where_transactions(from_filter.or(to_filter))
        .join_mode(JoinMode::JoinAll)
        .select_block_fields([
            BlockField::Number,
            BlockField::Timestamp,
            BlockField::Hash,
            BlockField::BaseFeePerGas,
            BlockField::Miner,
            BlockField::GasUsed,
            BlockField::GasLimit,
        ])
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::From,
            TransactionField::To,
            TransactionField::Value,
            TransactionField::Input,
            TransactionField::BlockNumber,
            TransactionField::BlockHash,
            TransactionField::Gas,
            TransactionField::GasPrice,
            TransactionField::GasUsed,
            TransactionField::Nonce,
            TransactionField::Status,
            TransactionField::ContractAddress,
            TransactionField::Type,
            TransactionField::EffectiveGasPrice,
        ])
        .select_log_fields([
            LogField::TransactionHash,
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
            LogField::LogIndex,
            LogField::Removed,
        ])
        .select_trace_fields([
            TraceField::TransactionHash,
            TraceField::Type,
            TraceField::CallType,
            TraceField::From,
            TraceField::To,
            TraceField::Value,
            TraceField::TraceAddress,
            TraceField::Input,
            TraceField::Output,
            TraceField::Error,
            TraceField::Gas,
            TraceField::GasUsed,
            TraceField::Subtraces,
            TraceField::Address,
            TraceField::Sighash,
            TraceField::Author,
            TraceField::RewardType,
            TraceField::RefundAddress,
            TraceField::Balance,
        ]);
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    Ok(query)
}

/// Builds a query for a single transaction by hash, with block, logs, and traces.
///
/// Use with `Client::get()` for a one-shot fetch. Response can be parsed with
/// `paralens::ingest::bundle_from_response`.
pub fn transaction_by_hash_query(tx_hash: &str) -> anyhow::Result<Query> {
    let query = Query::new()
        .from_block(0)
        .where_transactions(TransactionFilter::all().and_hash([tx_hash])?)
        .join_mode(JoinMode::JoinAll)
        .select_block_fields([
            BlockField::Number,
            BlockField::Timestamp,
            BlockField::Hash,
            BlockField::BaseFeePerGas,
            BlockField::Miner,
            BlockField::GasUsed,
            BlockField::GasLimit,
        ])
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::From,
            TransactionField::To,
            TransactionField::Value,
            TransactionField::Input,
            TransactionField::BlockNumber,
            TransactionField::BlockHash,
            TransactionField::Gas,
            TransactionField::GasPrice,
            TransactionField::GasUsed,
            TransactionField::Nonce,
            TransactionField::Status,
            TransactionField::ContractAddress,
            TransactionField::Type,
            TransactionField::EffectiveGasPrice,
        ])
        .select_log_fields([
            LogField::TransactionHash,
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
            LogField::LogIndex,
            LogField::Removed,
        ])
        .select_trace_fields([
            TraceField::TransactionHash,
            TraceField::Type,
            TraceField::CallType,
            TraceField::From,
            TraceField::To,
            TraceField::Value,
            TraceField::TraceAddress,
            TraceField::Input,
            TraceField::Output,
            TraceField::Error,
            TraceField::Gas,
            TraceField::GasUsed,
            TraceField::Subtraces,
            TraceField::Address,
            TraceField::Sighash,
            TraceField::Author,
            TraceField::RewardType,
            TraceField::RefundAddress,
            TraceField::Balance,
        ]);
    Ok(query)
}

/// Builds a traces-only query for a block range.
/// Use with a traces-capable endpoint when the main response has no traces.
pub fn traces_for_block_range_query(from_block: u64, to_block_excl: u64) -> Query {
    Query::new()
        .from_block(from_block)
        .to_block_excl(to_block_excl)
        .where_traces(TraceFilter::all())
        .select_trace_fields([
            TraceField::TransactionHash,
            TraceField::Type,
            TraceField::From,
            TraceField::To,
            TraceField::Value,
            TraceField::TraceAddress,
            TraceField::Author,
            TraceField::RewardType,
            TraceField::RefundAddress,
            TraceField::Balance,
        ])
}

/// Wallet transaction reference extracted from a HyperSync `collect` response.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WalletTxRef {
    pub hash: String,
    pub block_number: u64,
    pub tx_index: u32,
}

/// Extract transaction hashes from a HyperSync response (order not guaranteed).
pub fn transaction_hashes_from_response(response: &hypersync_client::QueryResponse) -> Vec<String> {
    wallet_transactions_from_response(response)
        .into_iter()
        .map(|tx| tx.hash)
        .collect()
}

/// Extract `(hash, block_number, tx_index)` for every transaction in a HyperSync response.
pub fn wallet_transactions_from_response(
    response: &hypersync_client::QueryResponse,
) -> Vec<WalletTxRef> {
    use hypersync_client::format::Hex;

    let mut out = Vec::new();
    for chunk in &response.data.transactions {
        for tx in chunk {
            let Some(hash) = tx.hash.as_ref() else {
                continue;
            };
            let hash = hash.encode_hex();
            let block_number = tx.block_number.map(u64::from).unwrap_or(0);
            let tx_index = tx
                .transaction_index
                .map(|i| u64::from(i).min(u32::MAX as u64) as u32)
                .unwrap_or(0);
            out.push(WalletTxRef {
                hash,
                block_number,
                tx_index,
            });
        }
    }
    out
}

/// Deduplicate by hash, keeping the entry with the highest `(block_number, tx_index)`.
pub fn dedupe_wallet_transactions(txs: Vec<WalletTxRef>) -> Vec<WalletTxRef> {
    use std::collections::HashMap;

    let mut best: HashMap<String, WalletTxRef> = HashMap::new();
    for tx in txs {
        best.entry(tx.hash.clone())
            .and_modify(|existing| {
                if (tx.block_number, tx.tx_index) > (existing.block_number, existing.tx_index) {
                    *existing = tx.clone();
                }
            })
            .or_insert(tx);
    }
    let mut out: Vec<_> = best.into_values().collect();
    sort_wallet_transactions_recent_first(&mut out);
    out
}

/// Sort transactions newest-first by `(block_number, tx_index)`.
pub fn sort_wallet_transactions_recent_first(txs: &mut [WalletTxRef]) {
    txs.sort_by(|a, b| {
        b.block_number
            .cmp(&a.block_number)
            .then(b.tx_index.cmp(&a.tx_index))
            .then(a.hash.cmp(&b.hash))
    });
}

/// Keep only the `limit` most recent transactions.
pub fn take_recent(mut txs: Vec<WalletTxRef>, limit: usize) -> Vec<WalletTxRef> {
    sort_wallet_transactions_recent_first(&mut txs);
    txs.truncate(limit);
    txs
}

pub fn main() -> anyhow::Result<()> {
    Ok(())
}
