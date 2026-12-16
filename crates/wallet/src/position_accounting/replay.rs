//! Deterministic replay contracts for accounting reports.

use alloy_primitives::B256;

use crate::position_accounting::policy::AccountingPolicy;
use crate::position_accounting::storage::PositionStore;
use paralens_txn::l6_economic::outcome::TransactionEconomicOutcome;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplayCursor {
    pub chain_id: u64,
    pub block_number: u64,
    pub block_hash: B256,
    pub tx_index: u32,
    pub report_hash: String,
    pub policy_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    Store(String),
    Policy(String),
    NonCanonicalChain,
}

/// A finalized L6 outcome paired with the on-chain coordinates required to
/// replay it deterministically. The outcome itself is transaction-local and
/// carries no block/tx context, so the replay layer supplies it here.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplayRecord {
    pub chain_id: u64,
    pub block_number: u64,
    pub block_hash: B256,
    pub tx_index: u32,
    pub report_hash: String,
    pub outcome: TransactionEconomicOutcome,
}

pub trait ReportSource {
    fn next_report(&mut self) -> Option<ReplayRecord>;
}

pub trait ReplayEngine {
    fn apply_report(
        &mut self,
        store: &mut dyn PositionStore,
        policy: &AccountingPolicy,
        record: &ReplayRecord,
    ) -> Result<ReplayCursor, ReplayError>;
}
