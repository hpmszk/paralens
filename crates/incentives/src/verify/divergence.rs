//! Classifying the gap between a reconstruction and a claim.
//!
//! The discipline here is that **`Unexplained` is the only finding**, and it is
//! reached last. Everything else names a reason the two numbers were never
//! going to agree, which is our model being incomplete rather than Merkl's
//! arithmetic being wrong. Defaulting the other way would turn every unmodelled
//! campaign feature into a false accusation.

use rust_decimal::Decimal;

use crate::campaign::rules::ScoringRules;
use crate::positions::anchor::{AnchorFailure, AnchorReport};

/// Share divergence beyond which a difference is worth explaining.
///
/// One part in ten thousand. Below this the difference is rounding and sampling
/// cadence: shares are exact decimals, but each is a division, and the window
/// is sampled at block boundaries rather than continuously.
pub const DEFAULT_TOLERANCE: &str = "0.0001";

/// Why a reconstruction and a claim disagree.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DivergenceClass {
    /// Agreement within tolerance.
    WithinTolerance,
    /// The asset accrues without emitting transfers, so no event reconstruction
    /// can track it. Not a discrepancy — a limit of the method.
    Rebasing,
    /// The reconstruction did not reproduce chain state for some other reason,
    /// so it is not evidence of anything.
    ReconstructionFailed,
    /// The campaign's scoring is not plain time-weighted proportionality, so
    /// reward share was never meant to equal contribution share.
    ScoringRule,
    /// Eligibility is gated on chain state, so the claim reflects only the
    /// periods that qualified while the reconstruction counts every block.
    Eligibility,
    /// The recipient holds nothing directly; a forwarder holds it for them, and
    /// the balance we rebuilt is not the balance they were scored on.
    Forwarding,
    /// None of the above. **This is the finding.**
    Unexplained,
}

impl DivergenceClass {
    /// Whether this class is a verification finding rather than a limitation.
    #[must_use]
    pub fn is_finding(self) -> bool {
        matches!(self, Self::Unexplained)
    }
}

/// What is known about a recipient, for classifying its divergence.
#[derive(Debug, Clone, Copy)]
pub struct DivergenceContext<'a> {
    pub anchor: Option<&'a AnchorReport>,
    pub rules: &'a ScoringRules,
    /// Whether the recipient directly holds the incentivized asset.
    pub holds_directly: bool,
}

/// Classify a signed share divergence.
///
/// Explanations are tried before `Unexplained`, most specific first: a broken
/// reconstruction cannot evidence anything, so it outranks a rules-based
/// explanation, which in turn outranks the residual.
#[must_use]
pub fn classify(
    divergence: Decimal,
    tolerance: Decimal,
    context: &DivergenceContext<'_>,
) -> DivergenceClass {
    // A reconstruction that failed its anchor is not evidence, whatever the
    // numbers say — including when they happen to agree.
    if let Some(anchor) = context.anchor {
        match anchor.failure() {
            Some(AnchorFailure::Rebasing) => return DivergenceClass::Rebasing,
            Some(AnchorFailure::IncompleteLog | AnchorFailure::Divergent) => {
                return DivergenceClass::ReconstructionFailed
            }
            None => {}
        }
    } else {
        return DivergenceClass::ReconstructionFailed;
    }

    if divergence.abs() <= tolerance {
        return DivergenceClass::WithinTolerance;
    }

    if !context.holds_directly {
        return DivergenceClass::Forwarding;
    }
    if !context.rules.is_proportional()
        || context.rules.blacklist_len > 0
        || context.rules.whitelist_len > 0
    {
        return DivergenceClass::ScoringRule;
    }
    if context.rules.eligibility_gated {
        return DivergenceClass::Eligibility;
    }

    DivergenceClass::Unexplained
}

/// The configured tolerance.
#[must_use]
pub fn default_tolerance() -> Decimal {
    Decimal::from_str_exact(DEFAULT_TOLERANCE).unwrap_or(Decimal::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Address, U256};

    use crate::positions::anchor::{verify, AnchorObservation};
    use crate::positions::series::BalanceSeries;

    fn good_anchor() -> AnchorReport {
        let series = BalanceSeries::build(
            Address::repeat_byte(0x11),
            Address::repeat_byte(0x22),
            100,
            U256::from(1_000u64),
            Vec::new(),
        );
        verify(
            &series,
            &[AnchorObservation {
                block: 110,
                balance: U256::from(1_000u64),
            }],
        )
    }

    fn rebasing_anchor() -> AnchorReport {
        let series = BalanceSeries::build(
            Address::repeat_byte(0x11),
            Address::repeat_byte(0x22),
            100,
            U256::from(1_000u64),
            Vec::new(),
        );
        verify(
            &series,
            &[
                AnchorObservation {
                    block: 110,
                    balance: U256::from(1_001u64),
                },
                AnchorObservation {
                    block: 120,
                    balance: U256::from(1_002u64),
                },
            ],
        )
    }

    fn rules(json: &str) -> ScoringRules {
        let raw = serde_json::value::RawValue::from_string(json.to_string()).expect("raw");
        ScoringRules::parse(Some(&raw))
    }

    fn plain_rules() -> ScoringRules {
        rules(
            r#"{"blacklist":[],"whitelist":[],
                "computeScoreParameters":{"computeMethod":"genericTimeWeighted"}}"#,
        )
    }

    fn dec(text: &str) -> Decimal {
        Decimal::from_str_exact(text).expect("decimal")
    }

    #[test]
    fn agreement_within_tolerance_is_not_a_finding() {
        let anchor = good_anchor();
        let rules = plain_rules();
        let class = classify(
            dec("0.00005"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
            },
        );
        assert_eq!(class, DivergenceClass::WithinTolerance);
        assert!(!class.is_finding());
    }

    #[test]
    fn a_real_gap_with_nothing_to_explain_it_is_the_finding() {
        let anchor = good_anchor();
        let rules = plain_rules();
        let class = classify(
            dec("0.05"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
            },
        );
        assert_eq!(class, DivergenceClass::Unexplained);
        assert!(class.is_finding());
    }

    #[test]
    fn a_rebasing_asset_outranks_everything_including_agreement() {
        // The reconstruction cannot track this asset at all, so even a number
        // that happens to line up is not evidence.
        let anchor = rebasing_anchor();
        let rules = plain_rules();
        for divergence in ["0", "0.5"] {
            let class = classify(
                dec(divergence),
                default_tolerance(),
                &DivergenceContext {
                    anchor: Some(&anchor),
                    rules: &rules,
                    holds_directly: true,
                },
            );
            assert_eq!(class, DivergenceClass::Rebasing);
            assert!(!class.is_finding());
        }
    }

    #[test]
    fn a_missing_anchor_is_never_a_finding() {
        // No verification was performed, so nothing has been established.
        let rules = plain_rules();
        let class = classify(
            dec("0.9"),
            default_tolerance(),
            &DivergenceContext {
                anchor: None,
                rules: &rules,
                holds_directly: true,
            },
        );
        assert_eq!(class, DivergenceClass::ReconstructionFailed);
        assert!(!class.is_finding());
    }

    #[test]
    fn forwarding_explains_a_gap_before_the_rules_do() {
        let anchor = good_anchor();
        let rules = plain_rules();
        let class = classify(
            dec("0.3"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: false,
            },
        );
        assert_eq!(class, DivergenceClass::Forwarding);
    }

    #[test]
    fn a_blacklist_explains_a_gap() {
        let anchor = good_anchor();
        let listed = rules(
            r#"{"blacklist":["0x1"],"whitelist":[],
                "computeScoreParameters":{"computeMethod":"genericTimeWeighted"}}"#,
        );
        let class = classify(
            dec("0.3"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &listed,
                holds_directly: true,
            },
        );
        assert_eq!(class, DivergenceClass::ScoringRule);
    }

    #[test]
    fn an_eligibility_hook_explains_a_gap() {
        let anchor = good_anchor();
        let gated = rules(
            r#"{"blacklist":[],"whitelist":[],
                "hooks":[{"healthFactorThreshold":"2"}],
                "computeScoreParameters":{"computeMethod":"genericTimeWeighted"}}"#,
        );
        let class = classify(
            dec("0.3"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &gated,
                holds_directly: true,
            },
        );
        assert_eq!(class, DivergenceClass::Eligibility);
    }

    #[test]
    fn only_unexplained_counts_as_a_finding() {
        use DivergenceClass::*;
        for class in [
            WithinTolerance,
            Rebasing,
            ReconstructionFailed,
            ScoringRule,
            Eligibility,
            Forwarding,
        ] {
            assert!(!class.is_finding(), "{class:?} must not be a finding");
        }
        assert!(Unexplained.is_finding());
    }
}
