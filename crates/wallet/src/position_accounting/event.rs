//! Accounting events derived from L6 outcomes.

use alloy_primitives::{Address, U256};

use crate::position_accounting::lot::LotId;
use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l6_economic::outcome::TransactionEconomicOutcome;
use paralens_txn::l6_economic::policy::FixedPointAmount;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AccountingEvent {
    pub report_hash: String,
    pub subject: Address,
    pub kind: AccountingEventKind,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AccountingEventKind {
    InventoryAcquired { asset: LaneId, quantity: U256 },
    InventoryDisposed { asset: LaneId, quantity: U256 },
    PositionOpened,
    PositionModified,
    PositionClosed,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RealizationEvent {
    pub disposal_report_hash: String,
    /// Block the disposal landed in, so durable stores can rewind events past a
    /// reorg point with a plain block filter. `0` on records persisted before
    /// this field existed.
    #[serde(default)]
    pub disposal_block: u64,
    /// Holder whose lots were disposed, so realized PnL can be scoped to one
    /// wallet when an outcome touches several subjects.
    pub subject: Address,
    pub asset: LaneId,
    pub quantity: U256,
    pub matched_lots: Vec<LotId>,
    pub proceeds: Option<FixedPointAmount>,
    pub cost_basis: Option<FixedPointAmount>,
    pub realized_pnl: Option<FixedPointAmount>,
}

pub trait AccountingEventMapper {
    fn events_from_outcome(&self, outcome: &TransactionEconomicOutcome) -> Vec<AccountingEvent>;
}
