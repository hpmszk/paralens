//! Deterministic replay contracts for accounting reports.

use alloy_primitives::B256;

use crate::l6_economic::outcome::TransactionEconomicOutcome;
use crate::position_accounting::policy::AccountingPolicy;
use crate::position_accounting::storage::PositionStore;

#[derive(Debug, Clone, PartialEq, Eq)]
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

pub trait ReportSource {
    fn next_report(&mut self) -> Option<TransactionEconomicOutcome>;
}

pub trait ReplayEngine {
    fn apply_report(
        &mut self,
        store: &mut dyn PositionStore,
        policy: &AccountingPolicy,
        outcome: &TransactionEconomicOutcome,
    ) -> Result<ReplayCursor, ReplayError>;
}
