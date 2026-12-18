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
    transaction_by_hash_query_from(tx_hash, 0, None)
}

/// [`transaction_by_hash_query`] restricted to `[from_block, to_block_excl)`.
/// With the block known (from `eth_getTransactionByHash`), HyperSync reads one
/// block instead of scanning the chain.
pub fn transaction_by_hash_query_from(
    tx_hash: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Query> {
    let query = Query::new()
        .from_block(from_block)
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
        .select_trace_fields(full_trace_fields());
    Ok(match to_block_excl {
        Some(to) => query.to_block_excl(to),
        None => query,
    })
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

/// Logs of one ERC-20 `Transfer` topic touching one address, over a block range.
///
/// Two filters OR'd, because a holder can be either side of a transfer and a
/// single filter cannot express "topic1 **or** topic2". Selects only what
/// balance reconstruction needs — plus block numbers and timestamps, so a
/// caller can time-weight the result without a second round of per-block RPC.
///
/// This is the wide-range alternative to `eth_getLogs`, which public RPC tiers
/// cap severely (Alchemy's free tier at 10 blocks, QuickNode's discover plan at
/// 5). A campaign window is tens of thousands of blocks, so that path is not
/// viable and this one is.
///
/// # Errors
/// Returns an error when a filter cannot be built from the supplied hex.
pub fn token_transfer_logs_query(
    token: &str,
    holder_topic: &str,
    transfer_topic0: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Query> {
    let sender = LogFilter::all()
        .and_address(vec![token.to_string()])?
        .and_topic0(vec![transfer_topic0.to_string()])?
        .and_topic1(vec![holder_topic.to_string()])?;
    let receiver = LogFilter::all()
        .and_address(vec![token.to_string()])?
        .and_topic0(vec![transfer_topic0.to_string()])?
        .and_topic2(vec![holder_topic.to_string()])?;

    let mut query = Query::new()
        .from_block(from_block)
        .where_logs(sender.or(receiver))
        .select_block_fields([BlockField::Number, BlockField::Timestamp])
        .select_log_fields([
            LogField::Address,
            LogField::BlockNumber,
            LogField::LogIndex,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
        ]);
    if let Some(to) = to_block_excl {
        query = query.to_block_excl(to);
    }
    Ok(query)
}

/// Block numbers and timestamps over a range, with no log or tx filter.
///
/// Used to price the time axis of a reconstruction: the anchor block and the
/// window bounds need timestamps even when no transfer happened at them.
#[must_use]
pub fn block_timestamps_query(from_block: u64, to_block_excl: u64) -> Query {
    Query::new()
        .from_block(from_block)
        .to_block_excl(to_block_excl)
        .select_block_fields([BlockField::Number, BlockField::Timestamp])
}

#[cfg(test)]
mod transfer_query_tests {
    use super::*;

    const TRANSFER: &str = "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";
    const TOKEN: &str = "0x23f5e9c35820f4bab695ac1f19c203cc3f8e1e11";
    const HOLDER_TOPIC: &str = "0x000000000000000000000000b11c93f04bb7cc8d2d4aba47fcf73170bcea940d";

    /// Pins the wire shape of the transfer scan.
    ///
    /// HyperSync treats the `logs` array as a disjunction, so "holder sent **or**
    /// received" is two filters, not one with two topic slots. Getting that
    /// wrong yields a query that matches only one direction — which returns
    /// plausible logs and a silently half-reconstructed balance, the kind of
    /// error no downstream assertion would catch.
    #[test]
    fn transfer_query_matches_both_sides_of_a_transfer() {
        let query =
            token_transfer_logs_query(TOKEN, HOLDER_TOPIC, TRANSFER, 26_000_000, Some(26_010_000))
                .expect("query builds");
        let json = serde_json::to_value(&query).expect("query serializes");

        assert_eq!(json["from_block"], 26_000_000);
        assert_eq!(json["to_block"], 26_010_000);

        let filters = json["logs"].as_array().expect("log filters");
        assert_eq!(filters.len(), 2, "one filter per side of the transfer");

        // Sender side: topic1 is the holder.
        assert_eq!(filters[0]["address"][0], TOKEN);
        assert_eq!(filters[0]["topics"][0][0], TRANSFER);
        assert_eq!(filters[0]["topics"][1][0], HOLDER_TOPIC);

        // Receiver side: topic1 is left open, topic2 is the holder.
        assert_eq!(filters[1]["address"][0], TOKEN);
        assert_eq!(filters[1]["topics"][0][0], TRANSFER);
        assert!(
            filters[1]["topics"][1]
                .as_array()
                .expect("open slot")
                .is_empty(),
            "topic1 must be unconstrained on the receiver filter"
        );
        assert_eq!(filters[1]["topics"][2][0], HOLDER_TOPIC);
    }

    /// The time axis must come back with the logs, or reconstruction pays for a
    /// per-block RPC round-trip it does not need.
    #[test]
    fn transfer_query_selects_block_timestamps() {
        let query = token_transfer_logs_query(TOKEN, HOLDER_TOPIC, TRANSFER, 1, None)
            .expect("query builds");
        let json = serde_json::to_value(&query).expect("query serializes");
        let blocks = json["field_selection"]["block"]
            .as_array()
            .expect("block fields");
        assert!(blocks.iter().any(|field| field == "number"));
        assert!(blocks.iter().any(|field| field == "timestamp"));

        let logs = json["field_selection"]["log"]
            .as_array()
            .expect("log fields");
        for required in [
            "block_number",
            "log_index",
            "topic0",
            "topic1",
            "topic2",
            "data",
        ] {
            assert!(
                logs.iter().any(|field| field == required),
                "log field selection must include {required}"
            );
        }
    }

    #[test]
    fn an_open_ended_range_omits_to_block() {
        let query = token_transfer_logs_query(TOKEN, HOLDER_TOPIC, TRANSFER, 5, None)
            .expect("query builds");
        let json = serde_json::to_value(&query).expect("query serializes");
        assert_eq!(json["from_block"], 5);
        assert!(json.get("to_block").is_none_or(serde_json::Value::is_null));
    }
}
