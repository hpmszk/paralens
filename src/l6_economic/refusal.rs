//! Typed L6 refusal reasons.

use crate::l2_ledger::tvfg::LaneId;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EconomicRefusal {
    pub reason: EconomicRefusalReason,
    pub asset: Option<LaneId>,
    pub details: Option<String>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum EconomicRefusalReason {
    /// Core cannot match disposals to historical acquisition lots.
    RealizedPnlRequiresMultiTransactionState,
    /// Core cannot mark open lots or positions without a durable state view.
    UnrealizedPnlRequiresMultiTransactionState,
    /// Fee-on-transfer or rebasing balance truth requires balance-diff evidence.
    BalanceDiffRequired,
    /// A requested priced output has no pinned price for this asset.
    MissingPinnedPrice,
    /// Supplied valuation inputs conflict with the policy or transaction block.
    PricePolicyConflict,
    /// The position effect is known, but Core does not define accounting for it.
    UnsupportedPositionKind,
}

impl EconomicRefusal {
    #[must_use]
    pub fn realized_pnl_requires_state() -> Self {
        Self {
            reason: EconomicRefusalReason::RealizedPnlRequiresMultiTransactionState,
            asset: None,
            details: Some("realized PnL requires historical lots and disposal matching".into()),
        }
    }

    #[must_use]
    pub fn unrealized_pnl_requires_state() -> Self {
        Self {
            reason: EconomicRefusalReason::UnrealizedPnlRequiresMultiTransactionState,
            asset: None,
            details: Some("unrealized PnL requires open inventory or position state".into()),
        }
    }

    /// Flag that a fee-on-transfer or rebasing asset's TVFG delta may not equal
    /// the economically received/sent amount; balance-diff evidence is needed to
    /// be exact.
    #[must_use]
    pub fn balance_diff_required(asset: LaneId, detail: impl Into<String>) -> Self {
        Self {
            reason: EconomicRefusalReason::BalanceDiffRequired,
            asset: Some(asset),
            details: Some(detail.into()),
        }
    }
}
