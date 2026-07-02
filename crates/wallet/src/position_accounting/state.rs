//! Durable accounting state owned by the future engine.

use alloy_primitives::{Address, B256, U256};

use paralens::l2_ledger::tvfg::LaneId;
use crate::position_accounting::lot::{DebtLot, InventoryLot};

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct AccountingSubject {
    pub chain_id: u64,
    pub address: Address,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InventoryAccount {
    pub subject: AccountingSubject,
    pub asset: LaneId,
    pub balance: U256,
    pub open_lots: Vec<InventoryLot>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PositionAccount {
    pub subject: AccountingSubject,
    pub key: B256,
    pub kind: PositionAccountKind,
    pub collateral_lots: Vec<InventoryLot>,
    pub debt_lots: Vec<DebtLot>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum PositionAccountKind {
    Lp,
    Lending,
    Debt,
    Leveraged,
    BridgeReceivable,
    Nft,
}
