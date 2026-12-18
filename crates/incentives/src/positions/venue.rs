//! A recipient's position in the venue a lending campaign pays for.
//!
//! Cohort mode's first method rebuilds a holder's token balance from `Transfer`
//! logs and anchors it against `balanceOf`. That is exact, and it is only
//! possible for a token whose balance changes *only* through transfers. Lending
//! positions break both halves:
//!
//! * An Aave aToken's balance grows with the reserve's liquidity index between
//!   events — interest accrues with no `Transfer` — so a log-built series
//!   drifts from `balanceOf` and the I5 anchor rightly refuses it.
//! * Morpho Blue collateral and supply live inside the singleton's storage.
//!   There is no per-user token at all, so there is nothing to follow.
//!
//! What both venues *do* offer is an exact point read: the position as the
//! protocol itself accounts it, at any block. [`VenuePosition`] names which
//! read, per campaign type, and in the position's own base units — never
//! priced, so a ratio between two reads of the same holder moves only with the
//! position, not with a price.
//!
//! Selection is by campaign type and an identifier the campaign itself names
//! (`targetToken`, `market`), exactly as reader selection in derive mode is.
//! A type whose identifying params are absent, or whose semantics this module
//! has not been checked against real campaigns for, selects nothing — a
//! coverage gap the run reports, strictly better than reading the wrong thing.

use alloy_primitives::{Address, B256, U256};
use async_trait::async_trait;

use crate::adapters::AdapterError;
use crate::campaign::rules::ScoringRules;

/// Which side of a Morpho Blue market position a campaign pays for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MorphoRole {
    /// Raw collateral, in collateral-token base units. Collateral earns no
    /// interest and moves only on supply, withdrawal or liquidation.
    Collateral,
    /// Supply shares converted to loan-token assets, rounded down as Morpho
    /// rounds against the supplier.
    Supply,
    /// Borrow shares converted to loan-token assets, rounded up as Morpho
    /// rounds against the borrower.
    Borrow,
}

/// The position a lending campaign pays for, and how to read it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VenuePosition {
    /// An Aave interest-bearing reserve token. `balanceOf` is the supplied
    /// amount in the underlying's base units, accrued interest included.
    AaveReserveToken {
        /// The aToken, lowercase hex.
        token: String,
        /// Merkl-published decimals of the aToken (= the underlying's).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decimals: Option<u8>,
    },
    /// One role in one Morpho Blue market.
    MorphoMarket {
        /// The market id, lowercase hex.
        market: String,
        role: MorphoRole,
        /// Merkl-published decimals of the role's token: collateral token for
        /// `Collateral`, loan token otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decimals: Option<u8>,
    },
}

impl VenuePosition {
    /// The position a campaign of `kind` pays for, from the identifiers its own
    /// params name. `None` when the type is not a lending position this module
    /// reads, or its params do not name one.
    ///
    /// Deliberately absent, and why:
    ///
    /// * `AAVE_BORROW`, `AAVE_NET_LENDING` — no surveyed campaign names the debt
    ///   token, and a net position needs both sides of one reserve. Reading the
    ///   aToken alone would report supply as the net.
    /// * `AAVE_V4_*` — a different pool; the V3 aToken is not its position.
    /// * `EULER`, `DOLOMITE_*`, `UNISWAP_V4` — not lending positions of these
    ///   shapes, and not checked against real campaigns here.
    #[must_use]
    pub fn for_campaign(kind: &str, rules: &ScoringRules) -> Option<Self> {
        let market = || -> Option<String> {
            let id: B256 = rules.market_id.as_deref()?.parse().ok()?;
            Some(format!("{id:#x}"))
        };
        match kind.to_ascii_uppercase().as_str() {
            "AAVE_SUPPLY" => {
                let token: Address = rules.target_token.as_deref()?.parse().ok()?;
                Some(Self::AaveReserveToken {
                    token: format!("{token:#x}"),
                    decimals: rules.target_decimals,
                })
            }
            "MORPHOCOLLATERAL" => Some(Self::MorphoMarket {
                market: market()?,
                role: MorphoRole::Collateral,
                decimals: rules.collateral_decimals,
            }),
            "MORPHOSUPPLY" => Some(Self::MorphoMarket {
                market: market()?,
                role: MorphoRole::Supply,
                decimals: rules.loan_decimals,
            }),
            "MORPHOBORROW" => Some(Self::MorphoMarket {
                market: market()?,
                role: MorphoRole::Borrow,
                decimals: rules.loan_decimals,
            }),
            _ => None,
        }
    }

    /// A short label for what is read, for reports.
    #[must_use]
    pub fn describe(&self) -> &'static str {
        match self {
            Self::AaveReserveToken { .. } => "Aave supplied balance",
            Self::MorphoMarket {
                role: MorphoRole::Collateral,
                ..
            } => "Morpho collateral",
            Self::MorphoMarket {
                role: MorphoRole::Supply,
                ..
            } => "Morpho supplied assets",
            Self::MorphoMarket {
                role: MorphoRole::Borrow,
                ..
            } => "Morpho borrowed assets",
        }
    }
}

/// Reads one [`VenuePosition`] for any holder at any block.
///
/// Built once per run, so a reader that resolves immutable parameters (a Morpho
/// market's params and decimals) does it once rather than per read.
#[async_trait]
pub trait VenuePositionReader: Send + Sync {
    /// The holder's position at `block`, in the position's base units.
    ///
    /// An error is "could not read", never zero: a failed read that returned
    /// zero would report an exit that did not happen.
    async fn position(&self, holder: Address, block: u64) -> Result<U256, AdapterError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKET: &str = "0x54cf9be57fdfa6457a660991907434ff9d295c465a603a50126ff647d50b7354";

    fn rules(json: &str) -> ScoringRules {
        let raw = serde_json::value::RawValue::from_string(json.to_string()).expect("raw");
        ScoringRules::parse(Some(&raw))
    }

    #[test]
    fn aave_supply_reads_the_campaigns_own_atoken() {
        let r = rules(
            r#"{"targetToken":"0x4F5923Fc5FD4a93352581b38B7cD26943012DECF","decimalsTargetToken":"18"}"#,
        );
        assert_eq!(
            VenuePosition::for_campaign("AAVE_SUPPLY", &r),
            Some(VenuePosition::AaveReserveToken {
                token: "0x4f5923fc5fd4a93352581b38b7cd26943012decf".into(),
                decimals: Some(18),
            })
        );
    }

    #[test]
    fn morpho_types_read_the_matching_role_with_that_roles_decimals() {
        let r = rules(&format!(
            r#"{{"market":"{MARKET}","decimalsLoanToken":"6","decimalsCollateralToken":"18"}}"#
        ));
        for (kind, role, decimals) in [
            ("MORPHOCOLLATERAL", MorphoRole::Collateral, 18),
            ("MORPHOSUPPLY", MorphoRole::Supply, 6),
            ("MORPHOBORROW", MorphoRole::Borrow, 6),
        ] {
            assert_eq!(
                VenuePosition::for_campaign(kind, &r),
                Some(VenuePosition::MorphoMarket {
                    market: MARKET.into(),
                    role,
                    decimals: Some(decimals),
                }),
                "{kind}"
            );
        }
    }

    #[test]
    fn a_type_without_its_identifier_selects_nothing() {
        let empty = rules("{}");
        for kind in [
            "AAVE_SUPPLY",
            "MORPHOCOLLATERAL",
            "MORPHOSUPPLY",
            "MORPHOBORROW",
        ] {
            assert_eq!(VenuePosition::for_campaign(kind, &empty), None, "{kind}");
        }
    }

    #[test]
    fn unverified_or_non_lending_types_select_nothing_even_with_identifiers() {
        // An AAVE_BORROW or NET_LENDING campaign handed an aToken would read
        // supply and report it as debt or as the net — a confident wrong number.
        let r = rules(&format!(
            r#"{{"market":"{MARKET}","targetToken":"0x4F5923Fc5FD4a93352581b38B7cD26943012DECF"}}"#
        ));
        for kind in [
            "AAVE_BORROW",
            "AAVE_NET_LENDING",
            "AAVE_V4_HUB_NET_LENDING",
            "EULER",
            "DOLOMITE_NET_LENDING",
            "UNISWAP_V4",
            "ERC20LOGPROCESSOR",
            "",
        ] {
            assert_eq!(VenuePosition::for_campaign(kind, &r), None, "{kind}");
        }
    }

    #[test]
    fn selection_is_case_insensitive_on_the_type() {
        let r = rules(&format!(r#"{{"market":"{MARKET}"}}"#));
        assert!(VenuePosition::for_campaign("morphocollateral", &r).is_some());
    }

    #[test]
    fn the_description_names_the_read() {
        let r = rules(&format!(r#"{{"market":"{MARKET}"}}"#));
        let position = VenuePosition::for_campaign("MORPHOCOLLATERAL", &r).expect("position");
        assert_eq!(position.describe(), "Morpho collateral");
    }
}
