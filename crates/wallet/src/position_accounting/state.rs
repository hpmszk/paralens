//! Durable accounting state owned by the future engine.

use alloy_primitives::{Address, B256, U256};

use crate::position_accounting::lot::{DebtLot, InventoryLot};
use paralens_txn::l2_ledger::tvfg::LaneId;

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

/// One side of one protocol position, carried across transactions.
///
/// Keyed by `(subject, venue, kind, asset)`. The venue matters: without it two
/// Morpho markets held by the same address would collapse into a single
/// balance, and the whole point of this ledger is per-market exposure.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PositionAccount {
    pub subject: AccountingSubject,
    /// Venue identifier — a Morpho Blue market id, or zero for protocols that
    /// expose no sub-venue.
    pub key: B256,
    pub kind: PositionAccountKind,
    /// The asset this balance is denominated in.
    pub asset: LaneId,
    /// Running balance in the asset's base units.
    ///
    /// Non-negative by construction: withdrawing more than is held saturates at
    /// zero rather than wrapping, because a negative supplied balance is not a
    /// thing that can happen on chain and a wrapped `U256` would read as
    /// astronomically large.
    pub balance: U256,
    pub collateral_lots: Vec<InventoryLot>,
    pub debt_lots: Vec<DebtLot>,
}

impl PositionAccount {
    /// An empty account for `(subject, venue, kind, asset)`.
    #[must_use]
    pub fn empty(
        subject: AccountingSubject,
        key: B256,
        kind: PositionAccountKind,
        asset: LaneId,
    ) -> Self {
        Self {
            subject,
            key,
            kind,
            asset,
            balance: U256::ZERO,
            collateral_lots: Vec::new(),
            debt_lots: Vec::new(),
        }
    }

    /// Apply a signed change, saturating at zero.
    pub fn apply_signed(&mut self, signed: alloy_primitives::I256) {
        if signed.is_negative() {
            let magnitude =
                U256::from_str_radix(&signed.unsigned_abs().to_string(), 10).unwrap_or(U256::ZERO);
            self.balance = self.balance.saturating_sub(magnitude);
        } else {
            let magnitude = U256::from_str_radix(&signed.to_string(), 10).unwrap_or(U256::ZERO);
            self.balance = self.balance.saturating_add(magnitude);
        }
    }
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
