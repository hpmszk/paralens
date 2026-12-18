//! Inventory and debt lots for multi-transaction accounting.

use alloy_primitives::{Address, I256, U256};

use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l6_economic::policy::FixedPointAmount;

pub type LotId = String;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InventoryLot {
    pub id: LotId,
    pub subject: Address,
    pub asset: LaneId,
    pub quantity_remaining: U256,
    pub acquisition_cost: Option<FixedPointAmount>,
    pub acquisition_block: u64,
    pub acquisition_report_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DebtLot {
    pub id: LotId,
    pub subject: Address,
    pub asset: LaneId,
    pub principal_remaining: U256,
    pub signed_quantity: I256,
    pub opened_block: u64,
    pub opening_report_hash: String,
}
