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

#[cfg(test)]
mod tests {
    use super::*;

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
