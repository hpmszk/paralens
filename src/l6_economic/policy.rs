//! Deterministic L6 economic policies.

use std::collections::BTreeMap;

use alloy_primitives::I256;

use crate::l2_ledger::tvfg::LaneId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedPointAmount {
    pub value: I256,
    pub scale: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedPrice {
    pub asset: LaneId,
    pub quote_asset: LaneId,
    pub asset_decimals: u8,
    pub price: FixedPointAmount,
    pub source_id: String,
    pub as_of_block: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceSnapshot {
    pub snapshot_id: String,
    pub prices: BTreeMap<LaneId, PinnedPrice>,
}

impl PriceSnapshot {
    #[must_use]
    pub fn price_for(&self, asset: LaneId) -> Option<&PinnedPrice> {
        self.prices.get(&asset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PricePolicy {
    TokenDeltaOnly,
    PinnedSnapshot {
        snapshot_id: String,
        quote_asset: LaneId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GasAttribution {
    TxSigner,
    EconomicActor,
    ReportOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeePolicy {
    ReportSeparately,
    IncludeInTransactionOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EconomicPolicy {
    pub price_policy: PricePolicy,
    pub gas_attribution: GasAttribution,
    pub fee_policy: FeePolicy,
    pub require_balance_diff_for_fot_or_rebasing: bool,
}

impl Default for EconomicPolicy {
    fn default() -> Self {
        Self {
            price_policy: PricePolicy::TokenDeltaOnly,
            gas_attribution: GasAttribution::ReportOnly,
            fee_policy: FeePolicy::ReportSeparately,
            require_balance_diff_for_fot_or_rebasing: true,
        }
    }
}
