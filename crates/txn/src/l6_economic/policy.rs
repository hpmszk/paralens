//! Deterministic L6 economic policies.

use std::collections::BTreeMap;

use alloy_primitives::I256;

use crate::l2_ledger::tvfg::LaneId;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FixedPointAmount {
    pub value: I256,
    pub scale: u32,
}

/// How much to trust a pinned price, given its derivation.
///
/// Variants are declared low-to-high so the derived `Ord` makes
/// `High > Medium > Low`; callers can compare and pick the strongest source.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum PriceConfidence {
    /// Thin-pool or spot-reserve pricing that is plausibly manipulable.
    Low,
    /// Deep-pool DEX TWAP, or a derivative requiring an on-chain exchange-rate
    /// read that resolves to a high-confidence underlying.
    Medium,
    /// Authoritative on-chain anchor: Chainlink feed, hardcoded/registry stable
    /// $1 peg, or a registry derivative resolved to such an anchor.
    High,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PinnedPrice {
    pub asset: LaneId,
    pub quote_asset: LaneId,
    pub asset_decimals: u8,
    pub price: FixedPointAmount,
    pub source_id: String,
    pub as_of_block: u64,
    /// Trust tier for this price's derivation.
    pub confidence: PriceConfidence,
    /// Pool liquidity in whole USD at the pinned block, when the source is a DEX
    /// pool. `None` for oracle/registry/derivative sources where it is not
    /// meaningful.
    pub liquidity_usd: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PriceSnapshot {
    pub snapshot_id: String,
    pub prices: BTreeMap<LaneId, PinnedPrice>,
    /// Per-asset reason a price could not be produced, keyed by lane. Rendered
    /// as `"<code>: <detail>"` so coverage gaps can be explained instead of
    /// surfacing an unexplained `unpriced`. Does not affect `snapshot_id`.
    pub failures: BTreeMap<LaneId, String>,
}

impl PriceSnapshot {
    #[must_use]
    pub fn price_for(&self, asset: LaneId) -> Option<&PinnedPrice> {
        self.prices.get(&asset)
    }

    /// Recorded failure reason for an asset that could not be priced.
    #[must_use]
    pub fn failure_for(&self, asset: LaneId) -> Option<&str> {
        self.failures.get(&asset).map(String::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PricePolicy {
    TokenDeltaOnly,
    PinnedSnapshot {
        snapshot_id: String,
        quote_asset: LaneId,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum GasAttribution {
    TxSigner,
    EconomicActor,
    ReportOnly,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum FeePolicy {
    ReportSeparately,
    IncludeInTransactionOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
            // Charge gas to the signer who paid it; net-after-gas only subtracts
            // it from the actor when the actor IS the signer.
            gas_attribution: GasAttribution::TxSigner,
            fee_policy: FeePolicy::ReportSeparately,
            require_balance_diff_for_fot_or_rebasing: true,
        }
    }
}
