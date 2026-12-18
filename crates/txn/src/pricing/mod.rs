//! Pricing source taxonomy shared across the valuation engine.
//!
//! The low-level RPC fetchers (Chainlink, Uniswap V2/V3) and the registry
//! derivation logic currently live in [`crate::economic_valuation`] because
//! they are tightly coupled to its private RPC client. This module owns the
//! cross-cutting *vocabulary* — confidence tiers and the typed reasons a price
//! could not be produced — so failures are reported honestly per asset instead
//! of collapsing to a silent `None`.

pub use crate::l6_economic::policy::PriceConfidence;

/// Why an asset could not be priced at a block. Recorded per asset on the
/// [`crate::l6_economic::PriceSnapshot`] so the UI can explain coverage gaps
/// instead of showing an unexplained `unpriced`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriceFailure {
    /// The asset is a kind the engine never prices (NFT / ERC-1155).
    UnsupportedAssetKind,
    /// `decimals()` could not be read (non-standard token, proxy revert).
    DecimalsUnavailable,
    /// The ETH/USD oracle was unavailable and this asset's only viable route
    /// needed it (native ETH, WETH, or a WETH-quoted pool).
    EthUsdUnavailable,
    /// A registry relation was found but its underlying asset could not be
    /// priced (e.g. an exotic collateral receipt whose underlying has no route).
    RegistryUnderlyingUnpriced,
    /// A registry derivative required an on-chain exchange-rate read that failed.
    ExchangeRateUnavailable,
    /// No Uniswap pool against USDC/USDT/WETH cleared the liquidity floor.
    NoLiquidPool,
    /// An RPC call failed while pricing this asset.
    Rpc(String),
    /// A registry relation kind that pricing does not yet derive (e.g. an
    /// unmapped Compound market or LP share). Recognized but intentionally
    /// not priced rather than guessed.
    DerivationNotSupported(String),
}

impl PriceFailure {
    /// Stable machine-readable tag for surfacing in CLI/report output.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedAssetKind => "unsupported_asset_kind",
            Self::DecimalsUnavailable => "decimals_unavailable",
            Self::EthUsdUnavailable => "eth_usd_unavailable",
            Self::RegistryUnderlyingUnpriced => "registry_underlying_unpriced",
            Self::ExchangeRateUnavailable => "exchange_rate_unavailable",
            Self::NoLiquidPool => "no_liquid_pool",
            Self::Rpc(_) => "rpc_error",
            Self::DerivationNotSupported(_) => "derivation_not_supported",
        }
    }
}

impl std::fmt::Display for PriceFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedAssetKind => write!(f, "unsupported asset kind (NFT/ERC-1155)"),
            Self::DecimalsUnavailable => write!(f, "token decimals() unavailable"),
            Self::EthUsdUnavailable => write!(f, "ETH/USD oracle unavailable"),
            Self::RegistryUnderlyingUnpriced => {
                write!(f, "registry underlying asset could not be priced")
            }
            Self::ExchangeRateUnavailable => write!(f, "on-chain exchange rate unavailable"),
            Self::NoLiquidPool => write!(f, "no Uniswap pool cleared the liquidity floor"),
            Self::Rpc(detail) => write!(f, "rpc error: {detail}"),
            Self::DerivationNotSupported(kind) => {
                write!(f, "registry relation '{kind}' not yet derivable")
            }
        }
    }
}

// ── Depeg-aware stable pricing ───────────────────────────────────────────────

use crate::l6_economic::policy::FixedPointAmount;
use alloy_primitives::I256;

/// The $1 peg in USD fixed-point at scale 8.
pub const USD_PEG_E8: i64 = 100_000_000;

/// The outcome of pricing a "stable" asset: the price to use, its confidence, and
/// whether the asset has visibly *depegged* from $1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PegAssessment {
    pub price: FixedPointAmount,
    pub confidence: PriceConfidence,
    /// `true` when an observed market price deviated from the peg beyond the
    /// threshold — the exact moments (USDC SVB wobble, UST collapse) when PnL
    /// matters most and a hardcoded $1 lies.
    pub depegged: bool,
}

/// Decide a stablecoin's USD price. Given an optionally-observed market price
/// (from the asset's own pool/oracle, at USD scale 8), return the peg ($1, High
/// confidence) when the asset is trading at par, or the *observed* price (Medium
/// confidence, `depegged = true`) when it has moved beyond `threshold_bps`.
///
/// This is the pure decision the stable-pricing branch should call instead of
/// hardcoding $1: with no observation it falls back to the peg (today's
/// behavior), but the moment a depeg is observable it stops lying.
#[must_use]
pub fn assess_peg(observed: Option<FixedPointAmount>, threshold_bps: u32) -> PegAssessment {
    let peg = FixedPointAmount {
        value: I256::try_from(USD_PEG_E8).expect("1e8 fits"),
        scale: 8,
    };
    let Some(observed) = observed else {
        return PegAssessment {
            price: peg,
            confidence: PriceConfidence::High,
            depegged: false,
        };
    };
    // Deviation in basis points: |observed − peg| * 10_000 / peg. Both at scale 8.
    let diff = (observed.value - peg.value).unsigned_abs();
    let deviation_bps = diff
        .checked_mul(alloy_primitives::U256::from(10_000u32))
        .map(|n| n / peg.value.unsigned_abs())
        .unwrap_or(alloy_primitives::U256::MAX);
    if deviation_bps > alloy_primitives::U256::from(threshold_bps) {
        PegAssessment {
            price: observed,
            confidence: PriceConfidence::Medium,
            depegged: true,
        }
    } else {
        PegAssessment {
            price: peg,
            confidence: PriceConfidence::High,
            depegged: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usd(cents_e6: i64) -> FixedPointAmount {
        // helper: value at scale 8 for a given e8 integer.
        FixedPointAmount {
            value: I256::try_from(cents_e6).unwrap(),
            scale: 8,
        }
    }

    #[test]
    fn no_observation_falls_back_to_peg() {
        let a = assess_peg(None, 200);
        assert_eq!(a.price.value, I256::try_from(USD_PEG_E8).unwrap());
        assert!(!a.depegged);
        assert_eq!(a.confidence, PriceConfidence::High);
    }

    #[test]
    fn at_par_uses_peg() {
        // $0.999 — within a 2% threshold → peg, not depegged.
        let a = assess_peg(Some(usd(99_900_000)), 200);
        assert!(!a.depegged);
        assert_eq!(a.price.value, I256::try_from(USD_PEG_E8).unwrap());
    }

    #[test]
    fn clear_depeg_uses_observed_price() {
        // $0.90 — a 10% depeg, well beyond 2% → use the real (lower) price.
        let a = assess_peg(Some(usd(90_000_000)), 200);
        assert!(a.depegged);
        assert_eq!(a.price.value, I256::try_from(90_000_000i64).unwrap());
        assert_eq!(a.confidence, PriceConfidence::Medium);
    }

    #[test]
    fn threshold_boundary_is_exclusive() {
        // Exactly 2% off ($0.98) with a 200 bps threshold → not depegged (uses >).
        let a = assess_peg(Some(usd(98_000_000)), 200);
        assert!(!a.depegged);
    }

    #[test]
    fn failure_codes_are_stable_and_distinct() {
        let failures = [
            PriceFailure::UnsupportedAssetKind,
            PriceFailure::DecimalsUnavailable,
            PriceFailure::EthUsdUnavailable,
            PriceFailure::RegistryUnderlyingUnpriced,
            PriceFailure::ExchangeRateUnavailable,
            PriceFailure::NoLiquidPool,
            PriceFailure::Rpc("boom".into()),
            PriceFailure::DerivationNotSupported("LpShare".into()),
        ];
        let codes: std::collections::BTreeSet<_> = failures.iter().map(|f| f.code()).collect();
        assert_eq!(codes.len(), failures.len(), "codes must be unique");
        // Display is non-empty and human-readable.
        for failure in &failures {
            assert!(!failure.to_string().is_empty());
        }
    }

    #[test]
    fn confidence_orders_high_above_low() {
        assert!(PriceConfidence::High > PriceConfidence::Medium);
        assert!(PriceConfidence::Medium > PriceConfidence::Low);
    }
}
