//! Stateful valuation snapshots for unrealized PnL.

use std::collections::BTreeMap;

use alloy_primitives::Address;

use paralens::l2_ledger::tvfg::LaneId;
use paralens::l6_economic::policy::{FixedPointAmount, PinnedPrice};
use crate::position_accounting::state::PositionAccount;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValuationSnapshot {
    pub snapshot_id: String,
    pub chain_id: u64,
    pub block_number: u64,
    pub prices: BTreeMap<LaneId, PinnedPrice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnrealizedPnl {
    pub subject: Address,
    pub position_key: alloy_primitives::B256,
    pub value: FixedPointAmount,
    pub snapshot_id: String,
}

pub trait ValuationSnapshotProvider {
    fn snapshot_for_block(&self, chain_id: u64, block_number: u64) -> Option<ValuationSnapshot>;
}

pub trait PositionValuator {
    fn unrealized_pnl(
        &self,
        position: &PositionAccount,
        snapshot: &ValuationSnapshot,
    ) -> Option<UnrealizedPnl>;
}
