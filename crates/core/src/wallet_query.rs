//! HyperSync query builders for wallet and transaction enrichment.

use hypersync_client::net_types::{
    block::BlockField,
    log::LogField,
    query::{JoinMode, Query},
    trace::TraceField,
    transaction::TransactionField,
    LogFilter, TraceFilter, TransactionFilter,
};

use crate::datastore::{wallet_txs_from_stored_chunk, StoredHyperSyncChunk};

pub use crate::datastore::wallet_index::{
    take_recent as take_recent_wallet_transactions,
    unique_wallet_transaction_count as count_unique_wallet_transactions,
};

/// Lightweight wallet tx index: hash + block metadata only (no logs/traces join).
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

/// Left-pad a `0x…` 20-byte address into its 32-byte log-topic form.
pub fn address_topic(address: &str) -> String {
    let hex = address.trim_start_matches("0x").to_ascii_lowercase();
    format!("0x{hex:0>64}")
}

/// Deep wallet-activity discovery: every transaction the wallet *participated
/// in*, not just the ones it signed or was called on. Three capture paths,
/// OR'd by HyperSync's union semantics with `JoinAll`:
///
/// * `tx.from/to ∈ {wallet}` — the classic index (signer + direct recipient);
/// * `log.topic1..3 = pad(wallet)` — the wallet as an *indexed event
///   participant*: ERC-20 `Transfer.to`, Morpho `onBehalf`/`receiver`/
///   `borrower`, `Approval.owner` via permit relayers — exactly the flows a
///   from/to index misses when a router or bundler signed the tx;
/// * `trace.from/to ∈ {wallet}` — internal native-ETH transfers and
///   smart-wallet calls with no log trail.
///
/// Selected fields stay minimal: enough to build the tx index and to let the
/// discovery policy attribute each hit to its capture path (log emitter +
/// topics for the registry/dust filter, trace value for the native filter).
pub fn wallet_activity_query(
    addresses: Vec<String>,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Query> {
    let from_filter = TransactionFilter::all().and_from(addresses.clone())?;
    let to_filter = TransactionFilter::all().and_to(addresses.clone())?;
    let topics: Vec<String> = addresses.iter().map(|a| address_topic(a)).collect();
    let log_filter = LogFilter::all()
        .and_topic1(topics.clone())?
        .or(LogFilter::all().and_topic2(topics.clone())?)
        .or(LogFilter::all().and_topic3(topics)?);
    let trace_filter = TraceFilter::all()
        .and_from(addresses.clone())?
        .or(TraceFilter::all().and_to(addresses)?);
    let mut query = Query::new()
        .from_block(from_block)
        .where_transactions(from_filter.or(to_filter))
        .where_logs(log_filter)
        .where_traces(trace_filter)
        .join_mode(JoinMode::JoinAll)
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::BlockNumber,
            TransactionField::TransactionIndex,
            TransactionField::From,
            TransactionField::To,
            // Sent-tx nonces let the completeness check account for every
            // nonce slot — EIP-7702 authorizations consume the authority's
            // nonce without a sent transaction, and slot accounting is how
            // that is told apart from a dropped transaction.
            TransactionField::Nonce,
        ])
        .select_log_fields([
            LogField::TransactionHash,
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
        ])
        .select_trace_fields([
            TraceField::TransactionHash,
            TraceField::From,
            TraceField::To,
            TraceField::Value,
            TraceField::Type,
        ]);
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    Ok(query)
}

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
        .select_transaction_fields(full_transaction_fields())
        .select_log_fields(full_log_fields())
        .select_trace_fields(full_trace_fields());
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    Ok(query)
}

/// Protocol-scoped activity: every transaction touching a **contract set**.
///
/// Two capture paths, OR'd by HyperSync's union semantics with `JoinAll`:
/// * `tx.to ∈ set` — direct calls to the protocol;
/// * `log.address ∈ set` — any tx in which a protocol contract *emitted an
///   event*, which catches bundler/aggregator-routed traffic where `tx.to` is a
///   third-party router. Every state-changing protocol interaction emits an
///   event from the protocol contract, so the log path is the authoritative
///   capture; the `tx.to` path additionally keeps reverted direct calls (which
///   emit no logs) visible for failed-action forensics.
pub fn protocol_activity_query(
    contracts: Vec<String>,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Query> {
    let to_filter = TransactionFilter::all().and_to(contracts.clone())?;
    let log_filter = LogFilter::all().and_address(contracts)?;
    let mut query = Query::new()
        .from_block(from_block)
        .where_transactions(to_filter)
        .where_logs(log_filter)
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
        .select_transaction_fields(full_transaction_fields())
        .select_log_fields(full_log_fields())
        .select_trace_fields(full_trace_fields());
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    Ok(query)
}

pub fn transaction_by_hash_query(tx_hash: &str) -> anyhow::Result<Query> {
    Ok(Query::new()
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
        .select_transaction_fields(full_transaction_fields())
        .select_log_fields(full_log_fields())
        .select_trace_fields(full_trace_fields()))
}

/// Chain-wide tx index: hash + block metadata for **every** transaction in a
/// block range, with no address or contract filter. The fast cursor-advancement
/// query for chain-scoped ingestion — mirrors [`wallet_index_query`] minus the
/// participant filter.
pub fn chain_tx_index_query(from_block: u64, to_block_excl: Option<u64>) -> Query {
    let mut query = Query::new()
        .from_block(from_block)
        // Explicit match-all seed: HyperSync returns rows for a table only when a
        // filter selects them, so a whole-chain query uses `all()` (as
        // `traces_for_block_range_query` does), not an omitted filter.
        .where_transactions(TransactionFilter::all())
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::BlockNumber,
            TransactionField::TransactionIndex,
        ]);
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    query
}

/// Chain-wide bulk enrichment: the full block/tx/log/trace `JoinAll` payload for
/// **every** transaction in a block range. This is [`wallet_enrichment_query`]
/// with the address filter removed — the production L0 path for chain-scoped
/// ingestion. Every downstream consumer (`build_enrichments`/`build_one`) is
/// already address-agnostic, so the only difference from the wallet path is the
/// absence of `.where_transactions(...)`, which makes HyperSync return whole
/// blocks rather than a participant subset.
pub fn chain_enrichment_query(from_block: u64, to_block_excl: Option<u64>) -> Query {
    let mut query = Query::new()
        .from_block(from_block)
        // Match every transaction in the range; `JoinAll` then pulls that tx's
        // logs, traces, and block. `all()` is the whole-chain seed — an omitted
        // filter returns no rows (HyperSync only emits filter-selected rows).
        .where_transactions(TransactionFilter::all())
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
        .select_transaction_fields(full_transaction_fields())
        .select_log_fields(full_log_fields())
        .select_trace_fields(full_trace_fields());
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    query
}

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

pub fn transaction_hashes_from_response(response: &hypersync_client::QueryResponse) -> Vec<String> {
    wallet_transactions_from_response(response)
        .into_iter()
        .map(|tx| tx.hash)
        .collect()
}

pub fn wallet_transactions_from_response(
    response: &hypersync_client::QueryResponse,
) -> Vec<WalletTxRef> {
    wallet_txs_from_stored_chunk(&StoredHyperSyncChunk::from(response))
}

pub use crate::datastore::wallet_index::{
    take_recent, unique_wallet_transaction_count, WalletTxRef,
};

fn full_transaction_fields() -> [TransactionField; 15] {
    [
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
    ]
}

fn full_log_fields() -> [LogField; 9] {
    [
        LogField::TransactionHash,
        LogField::Address,
        LogField::Topic0,
        LogField::Topic1,
        LogField::Topic2,
        LogField::Topic3,
        LogField::Data,
        LogField::LogIndex,
        LogField::Removed,
    ]
}

fn full_trace_fields() -> [TraceField; 19] {
    [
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
    ]
}
