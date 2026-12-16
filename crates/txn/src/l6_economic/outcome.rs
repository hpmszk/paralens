//! L6 transaction economic outcome types.

use alloy_primitives::{Address, I256, U256};

use crate::l2_ledger::tvfg::LaneId;
use crate::l6_economic::delta::InventoryDelta;
use crate::l6_economic::policy::{
    EconomicPolicy, FixedPointAmount, PinnedPrice, PriceConfidence, PriceSnapshot,
};
use crate::l6_economic::position_delta::PositionDelta;
use crate::l6_economic::refusal::{EconomicRefusal, EconomicRefusalReason};
use crate::l6_economic::structural_profit::StructuralProfit;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum TransactionOutcomeKind {
    ValueAndPositionDeltas,
    GasOnly,
    NonEconomic,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum AccountingClaimKind {
    RealizedPnl,
    UnrealizedPnl,
}

/// Why a realized PnL figure is deterministically computable for this
/// single transaction.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum RealizedPnlBasis {
    /// A position opened and closed within this one transaction (atomic or
    /// flash-funded arbitrage), so gross profit is the closed-cycle surplus and
    /// no future on-chain state is required to realize it.
    AtomicClosedCycle,
}

/// Token-native realized profit-and-loss for a single self-closing transaction.
///
/// L6 stays token-native by design; USD valuation of `gross_amount` (and the
/// net after gas) is performed by the valuation layer (`economic_valuation`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RealizedPnl {
    /// Address that retains the closed-cycle surplus.
    pub beneficiary: Address,
    /// Lane the surplus is denominated in.
    pub profit_asset: LaneId,
    /// Gross token-native surplus (before gas) for `beneficiary` in this lane.
    pub gross_amount: U256,
    /// Why this is computable (see [`RealizedPnlBasis`]).
    pub basis: RealizedPnlBasis,
    /// Structural primitives that produced the surplus.
    pub primitive_ids: Vec<crate::l3_structure::StructuralPrimitiveId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EconomicCost {
    pub payer: Option<Address>,
    pub asset: LaneId,
    pub amount: U256,
    pub kind: EconomicCostKind,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum EconomicCostKind {
    Gas,
    FlashLoanFee,
    ProposerPayment,
    ProtocolFee,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PricedDelta {
    pub inventory_delta: InventoryDelta,
    pub quote_asset: LaneId,
    pub unit_price: FixedPointAmount,
    /// Total quote value is optional until Core has a fixed-point decimal policy
    /// for each asset lane. It must never be approximated with floating point.
    pub quote_value: Option<FixedPointAmount>,
    pub price_source_id: String,
    pub price_snapshot_id: String,
    /// Trust tier inherited from the pinned price used to value this delta.
    pub price_confidence: PriceConfidence,
}

pub trait TransactionValuator {
    fn price_inventory_deltas(
        &self,
        inventory_deltas: &[InventoryDelta],
        snapshot: &PriceSnapshot,
    ) -> (Vec<PricedDelta>, Vec<EconomicRefusal>);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct PinnedSnapshotValuator;

impl TransactionValuator for PinnedSnapshotValuator {
    fn price_inventory_deltas(
        &self,
        inventory_deltas: &[InventoryDelta],
        snapshot: &PriceSnapshot,
    ) -> (Vec<PricedDelta>, Vec<EconomicRefusal>) {
        let mut priced = Vec::new();
        let mut refusals = Vec::new();

        for delta in inventory_deltas {
            match snapshot.price_for(delta.asset) {
                Some(price) => priced.push(priced_delta(delta, price, &snapshot.snapshot_id)),
                None => refusals.push(EconomicRefusal {
                    reason: EconomicRefusalReason::MissingPinnedPrice,
                    asset: Some(delta.asset),
                    details: Some("priced transaction outcome requires a pinned price".into()),
                }),
            }
        }

        (priced, refusals)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransactionEconomicOutcome {
    pub kind: TransactionOutcomeKind,
    pub subject: Option<Address>,
    pub inventory_deltas: Vec<InventoryDelta>,
    pub position_deltas: Vec<PositionDelta>,
    pub structural_profit: Vec<StructuralProfit>,
    pub costs: Vec<EconomicCost>,
    pub priced_deltas: Vec<PricedDelta>,
    /// Token-native realized PnL for self-closing transactions. Empty unless the
    /// intent is an arbitrage kind with a non-empty structural profit.
    pub realized_pnl: Vec<RealizedPnl>,
    pub unsupported_accounting_claims: Vec<AccountingClaimKind>,
    pub refusals: Vec<EconomicRefusal>,
    pub policy: EconomicPolicy,
}

impl TransactionEconomicOutcome {
    #[must_use]
    pub fn unsupported_claim_refusals(&self) -> Vec<EconomicRefusal> {
        self.unsupported_accounting_claims
            .iter()
            .map(|claim| match claim {
                AccountingClaimKind::RealizedPnl => EconomicRefusal::realized_pnl_requires_state(),
                AccountingClaimKind::UnrealizedPnl => {
                    EconomicRefusal::unrealized_pnl_requires_state()
                }
            })
            .collect()
    }
}

fn priced_delta(
    inventory_delta: &InventoryDelta,
    price: &PinnedPrice,
    price_snapshot_id: &str,
) -> PricedDelta {
    let quote_value = quote_value_for_delta(inventory_delta, price);
    PricedDelta {
        inventory_delta: inventory_delta.clone(),
        quote_asset: price.quote_asset,
        unit_price: price.price.clone(),
        quote_value: Some(quote_value),
        price_source_id: price.source_id.clone(),
        price_snapshot_id: price_snapshot_id.to_owned(),
        price_confidence: price.confidence,
    }
}

fn quote_value_for_delta(
    inventory_delta: &InventoryDelta,
    price: &PinnedPrice,
) -> FixedPointAmount {
    let divisor = I256::try_from(pow10(price.asset_decimals)).expect("10^decimals fits in I256");
    let value = inventory_delta
        .signed_quantity
        .checked_mul(price.price.value)
        .expect("fixed-point quote multiplication overflow")
        / divisor;
    FixedPointAmount {
        value,
        scale: price.price.scale,
    }
}

fn pow10(decimals: u8) -> U256 {
    let mut value = U256::from(1u8);
    for _ in 0..decimals {
        value = value.saturating_mul(U256::from(10u8));
    }
    value
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use alloy_primitives::{Address, B256, I256, U256};

    use super::*;
    use crate::l2_ledger::tvfg::AssetKind;
    use crate::l6_economic::delta::InventoryDirection;

    fn lane(id: u8) -> LaneId {
        B256::from([id; 32])
    }

    fn inventory_delta(asset: LaneId) -> InventoryDelta {
        InventoryDelta {
            subject: Address::from([1u8; 20]),
            node_id: 1,
            scope_id: None,
            asset,
            asset_kind: AssetKind::Erc20,
            quantity: U256::from(100u64),
            signed_quantity: I256::try_from(100i64).expect("small signed amount"),
            direction: InventoryDirection::Inflow,
            edge_ids: vec![0],
            evidence: Vec::new(),
        }
    }

    #[test]
    fn pinned_snapshot_valuator_refuses_missing_price() {
        let asset = lane(1);
        let snapshot = PriceSnapshot {
            snapshot_id: "prices-1".into(),
            prices: BTreeMap::new(),
            failures: BTreeMap::new(),
        };

        let (priced, refusals) =
            PinnedSnapshotValuator.price_inventory_deltas(&[inventory_delta(asset)], &snapshot);

        assert!(priced.is_empty());
        assert_eq!(refusals.len(), 1);
        assert_eq!(
            refusals[0].reason,
            EconomicRefusalReason::MissingPinnedPrice
        );
    }

    #[test]
    fn pinned_snapshot_valuator_uses_supplied_price_only() {
        let asset = lane(1);
        let quote_asset = lane(2);
        let price = PinnedPrice {
            asset,
            quote_asset,
            asset_decimals: 0,
            price: FixedPointAmount {
                value: I256::try_from(1_000_000i64).expect("small price"),
                scale: 6,
            },
            source_id: "snapshot-source".into(),
            as_of_block: 42,
            confidence: crate::l6_economic::policy::PriceConfidence::High,
            liquidity_usd: None,
        };
        let snapshot = PriceSnapshot {
            snapshot_id: "prices-1".into(),
            prices: BTreeMap::from([(asset, price)]),
            failures: BTreeMap::new(),
        };

        let (priced, refusals) =
            PinnedSnapshotValuator.price_inventory_deltas(&[inventory_delta(asset)], &snapshot);

        assert!(refusals.is_empty());
        assert_eq!(priced.len(), 1);
        assert_eq!(priced[0].quote_asset, quote_asset);
        assert_eq!(priced[0].price_snapshot_id, "prices-1");
        assert_eq!(
            priced[0].quote_value,
            Some(FixedPointAmount {
                value: I256::try_from(100_000_000i64).expect("small value"),
                scale: 6,
            })
        );
    }

    #[test]
    fn transaction_outcome_exposes_state_required_accounting_claims() {
        let outcome = TransactionEconomicOutcome {
            kind: TransactionOutcomeKind::NonEconomic,
            subject: None,
            inventory_deltas: Vec::new(),
            position_deltas: Vec::new(),
            structural_profit: Vec::new(),
            costs: Vec::new(),
            priced_deltas: Vec::new(),
            realized_pnl: Vec::new(),
            unsupported_accounting_claims: vec![
                AccountingClaimKind::RealizedPnl,
                AccountingClaimKind::UnrealizedPnl,
            ],
            refusals: Vec::new(),
            policy: EconomicPolicy::default(),
        };

        let refusals = outcome.unsupported_claim_refusals();
        assert_eq!(refusals.len(), 2);
        assert_eq!(
            refusals[0].reason,
            EconomicRefusalReason::RealizedPnlRequiresMultiTransactionState
        );
        assert_eq!(
            refusals[1].reason,
            EconomicRefusalReason::UnrealizedPnlRequiresMultiTransactionState
        );
    }
}
