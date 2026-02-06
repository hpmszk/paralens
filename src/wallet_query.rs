//! Builds HyperSync queries for wallet transaction enrichment.
//!
//! Fetches only transactions where the wallet is `from` or `to`, plus logs and traces
//! that belong to those transactions (joined by the server).
//!
//! For traces, a separate HyperSync traces endpoint can be used via `traces_for_block_range_query`.

use hypersync_client::net_types::{
    BlockField, JoinMode, LogField, Query, TraceField, TraceFilter, TransactionField, TransactionFilter,
};

/// Builds a HyperSync query that returns only wallet transactions and their logs/traces.
///
/// Filter: transactions where `from` is in `addresses` OR `to` is in `addresses`.
/// No broad log/trace filter is used — only data joined to these transactions is returned,
/// so the scan is limited to the wallet's activity.
///
/// # Arguments
/// * `addresses` - One or more wallet addresses (e.g. `["0x..."]`)
/// * `from_block` - First block to query (inclusive)
pub fn wallet_enrichment_query(
    addresses: Vec<String>,
    from_block: u64,
) -> anyhow::Result<Query> {
    let query = Query::new()
        .from_block(from_block)
        .where_transactions(
            TransactionFilter::all()
                .and_from(addresses.clone())?
                .or(TransactionFilter::all().and_to(addresses)?),
        )
        .join_mode(JoinMode::JoinAll)
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::From,
            TransactionField::To,
            TransactionField::Value,
            TransactionField::Input,
            TransactionField::Status,
            TransactionField::GasUsed,
            TransactionField::BlockNumber,
        ])
        .select_log_fields([
            LogField::TransactionHash,
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Data,
        ])
        .select_trace_fields([
            TraceField::TransactionHash,
            TraceField::Type,
            TraceField::From,
            TraceField::To,
            TraceField::Value,
            TraceField::TraceAddress,
        ]);
    Ok(query)
}

/// Builds a HyperSync query that returns a single transaction by hash, plus its logs and traces.
/// Use with `Client::get()` for a one-shot fetch (no stream).
pub fn transaction_by_hash_query(tx_hash: &str) -> anyhow::Result<Query> {
    let query = Query::new()
        .from_block(0)
        .where_transactions(TransactionFilter::all().and_hash([tx_hash])?)
        .join_mode(JoinMode::JoinAll)
        .select_block_fields([
            BlockField::Number,
            BlockField::Timestamp,
            BlockField::Hash,
        ])
        .select_transaction_fields([
            TransactionField::Gas,
            TransactionField::GasPrice,
            TransactionField::Nonce,
            TransactionField::BlockHash,
            TransactionField::Hash,
            TransactionField::From,
            TransactionField::To,
            TransactionField::Value,
            TransactionField::Input,
            TransactionField::Status,
            TransactionField::GasUsed,
            TransactionField::BlockNumber,
            TransactionField::ContractAddress,
            TransactionField::Type,
            TransactionField::EffectiveGasPrice
        ])
        .select_log_fields([
            LogField::TransactionHash,
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Data,
            LogField::LogIndex,
            LogField::Removed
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
            TraceField::Sighash
        ]);
    Ok(query)
}

/// URL for the HyperSync traces-only endpoint (use with a separate `Client`).
pub const TRACES_ENDPOINT_URL: &str = "https://eth-traces.hypersync.xyz/query";

/// Builds a traces-only query for the given block range.
/// Use with the traces endpoint client (`TRACES_ENDPOINT_URL`) when the main endpoint
/// returns no traces. Response will contain only traces; group by transaction hash client-side.
pub fn traces_for_block_range_query(
    from_block: u64,
    to_block_excl: u64,
) -> anyhow::Result<Query> {
    let query = Query::new()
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
        ]);
    Ok(query)
}