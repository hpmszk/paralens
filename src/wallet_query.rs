//! Builds HyperSync queries for wallet transaction enrichment.
//!
//! Fetches only transactions where the wallet is `from` or `to`, plus logs and traces
//! that belong to those transactions (joined by the server).

use hypersync_client::net_types::{
    JoinMode, LogField, Query, TraceField, TransactionField, TransactionFilter,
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
