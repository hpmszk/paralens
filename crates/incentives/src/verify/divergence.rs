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

/// Absolute share divergence below which a difference is never worth
/// explaining, whatever its relative size.
///
/// Keeps tiny shares from tripping on relative noise: a recipient holding
/// 0.001% of a pool can move several percent relative on a single rounding.
pub const DEFAULT_ABSOLUTE_TOLERANCE: &str = "0.00002";

/// Relative divergence below which a difference is rounding rather than signal.
///
/// A purely absolute tolerance is the wrong model and produced a misleading
/// first result: 1e-4 is 0.014% of a 0.73 share and 3% of a 0.003 share, so it
/// simultaneously over-flags the large holders and under-flags the small ones.
/// Measured against a live campaign, every recipient but one diverged by
/// *exactly* 0.071% — the signature of renormalization around a single
/// discrepant member, not of twenty independent errors. A relative band lets
/// that cohort through and leaves the outlier standing.
pub const DEFAULT_RELATIVE_TOLERANCE: &str = "0.005";

/// How often Merkl recomputes a campaign, in seconds.
///
/// Documented as "approximately every 2 hours". Used only to bound the
/// discretization error above — never to adjust a number.
pub const MERKL_COMPUTE_CADENCE_SECONDS: i64 = 7_200;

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
    /// The reconstruction window is shorter than the period the claim accrued
    /// over, and this recipient's balance changed inside it.
    ///
    /// Merkl's `amount` is cumulative to its latest published root, while the
    /// window here is clamped to the last TVL observation so a run's hash stays
    /// stable. For a recipient who held a constant balance the truncation
    /// cancels out of the share. For one who entered or exited it does not:
    /// their absolute contribution is fixed while everyone else's keeps
    /// growing, so a shorter denominator inflates their derived share.
    ///
    /// Observed on a live campaign — an address that exited ~40% through a
    /// seven-day window showed a −11.8% divergence, and the predicted ratio
    /// from the window lengths alone (0.889) matched the observed one (0.894).
    WindowAlignment,
    /// The divergence is within what Merkl's own recomputation cadence can
    /// explain for a recipient whose balance moved.
    ///
    /// Merkl recomputes roughly every two hours, so its integral is a step
    /// approximation. A balance change landing mid-interval is attributed to a
    /// boundary, which shifts that holder's contribution by up to one cadence —
    /// a relative error of at most `cadence / holding_duration` on their own
    /// share. A holder who never moved is unaffected, so the bound collapses to
    /// zero for them and this cannot become a catch-all.
    ///
    /// Measured: after pinning the window to Merkl's accrual cutoff, the one
    /// mover in a live campaign retained a 1.26% divergence against a bound of
    /// 3.39% from its 212,459-second holding.
    ComputationCadence,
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
    /// Whether the reconstruction window stops short of the campaign's end.
    pub window_provisional: bool,
    /// Whether this recipient's balance changed across the window.
    pub balance_changed: bool,
    /// Seconds this recipient actually held a non-zero balance.
    pub holding_seconds: i64,
}

/// The relative divergence a discretized integral can produce for a holder.
///
/// `cadence / holding_duration`, capped at 1. Zero when the holder never moved:
/// a constant balance is integrated identically however coarsely it is sampled.
#[must_use]
pub fn cadence_bound(balance_changed: bool, holding_seconds: i64) -> Decimal {
    if !balance_changed || holding_seconds <= 0 {
        return Decimal::ZERO;
    }
    let bound = Decimal::from(MERKL_COMPUTE_CADENCE_SECONDS)
        .checked_div(Decimal::from(holding_seconds))
        .unwrap_or(Decimal::ONE);
    bound.min(Decimal::ONE)
}

/// The tolerance band for a given claimed share.
///
/// The larger of the absolute floor and the relative band, so neither tiny nor
/// dominant shares are judged on the wrong scale.
#[must_use]
pub fn tolerance_for(claimed_share: Decimal) -> Decimal {
    let absolute = Decimal::from_str_exact(DEFAULT_ABSOLUTE_TOLERANCE).unwrap_or(Decimal::ZERO);
    let relative = Decimal::from_str_exact(DEFAULT_RELATIVE_TOLERANCE).unwrap_or(Decimal::ZERO);
    let scaled = claimed_share.abs() * relative;
    if scaled > absolute {
        scaled
    } else {
        absolute
    }
}

/// Classify a signed share divergence.
///
/// Explanations are tried before `Unexplained`, most specific first: a broken
/// reconstruction cannot evidence anything, so it outranks a rules-based
/// explanation, which in turn outranks the residual.
#[must_use]
pub fn classify(
    divergence: Decimal,
    claimed_share: Decimal,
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
    // A truncated window only biases recipients whose holding moved; a constant
    // holder's share is unaffected by where the window ends, so this must not
    // become a catch-all.
    if context.window_provisional && context.balance_changed {
        return DivergenceClass::WindowAlignment;
    }
    // Merkl's integral is a step approximation; a mover can legitimately differ
    // by up to one recompute interval's worth of its own holding.
    if context.balance_changed && claimed_share > Decimal::ZERO {
        let relative = (divergence / claimed_share).abs();
        if relative <= cadence_bound(context.balance_changed, context.holding_seconds) {
            return DivergenceClass::ComputationCadence;
        }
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

/// The absolute tolerance floor, for reporting.
#[must_use]
pub fn default_tolerance() -> Decimal {
    Decimal::from_str_exact(DEFAULT_ABSOLUTE_TOLERANCE).unwrap_or(Decimal::ZERO)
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
        // 0.5% of a 0.1 share is 0.0005, so a 0.0002 gap is comfortably inside.
        let class = classify(
            dec("0.0002"),
            dec("0.1"),
            tolerance_for(dec("0.1")),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 0,
            },
        );
        assert_eq!(class, DivergenceClass::WithinTolerance);
        assert!(!class.is_finding());
    }

    #[test]
    fn tolerance_scales_with_the_share_being_judged() {
        // The bug this fixes: a flat absolute band judges a dominant holder far
        // more harshly than a marginal one.
        let large = tolerance_for(dec("0.73"));
        let small = tolerance_for(dec("0.003"));
        assert!(large > small, "a bigger share earns a bigger absolute band");
        // Never below the absolute floor, so dust cannot trip on relative noise.
        assert!(tolerance_for(dec("0.0000001")) >= dec("0.00002"));
    }

    #[test]
    fn the_measured_cohort_passes_and_the_outlier_does_not() {
        // Real numbers from a live sky.money campaign: nineteen recipients
        // diverged by exactly 0.071% and one by -11.8%.
        let anchor = good_anchor();
        let rules = plain_rules();
        let context = DivergenceContext {
            anchor: Some(&anchor),
            rules: &rules,
            holds_directly: true,
            window_provisional: false,
            balance_changed: false,
            holding_seconds: 0,
        };

        // The cohort: 0.73044348 claimed vs 0.72992620 derived.
        let cohort_claimed = dec("0.73044348");
        let cohort_gap = cohort_claimed - dec("0.72992620");
        assert_eq!(
            classify(
                cohort_gap,
                cohort_claimed,
                tolerance_for(cohort_claimed),
                &context
            ),
            DivergenceClass::WithinTolerance
        );

        // The outlier: 0.00593827 claimed vs 0.00664192 derived.
        let outlier_claimed = dec("0.00593827");
        let outlier_gap = outlier_claimed - dec("0.00664192");
        assert_eq!(
            classify(
                outlier_gap,
                outlier_claimed,
                tolerance_for(outlier_claimed),
                &context
            ),
            DivergenceClass::Unexplained
        );
    }

    #[test]
    fn a_real_gap_with_nothing_to_explain_it_is_the_finding() {
        let anchor = good_anchor();
        let rules = plain_rules();
        let class = classify(
            dec("0.05"),
            dec("0.1"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 0,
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
                dec("0.1"),
                default_tolerance(),
                &DivergenceContext {
                    anchor: Some(&anchor),
                    rules: &rules,
                    holds_directly: true,
                    window_provisional: false,
                    balance_changed: false,
                    holding_seconds: 0,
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
            dec("0.1"),
            default_tolerance(),
            &DivergenceContext {
                anchor: None,
                rules: &rules,
                holds_directly: true,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 0,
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
            dec("0.1"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: false,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 0,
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
            dec("0.1"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &listed,
                holds_directly: true,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 0,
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
            dec("0.1"),
            default_tolerance(),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &gated,
                holds_directly: true,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 0,
            },
        );
        assert_eq!(class, DivergenceClass::Eligibility);
    }

    #[test]
    fn a_truncated_window_explains_a_mover_but_not_a_holder() {
        let anchor = good_anchor();
        let rules = plain_rules();

        // Exited mid-window on a clamped window: the comparison is not
        // apples-to-apples.
        let mover = classify(
            dec("-0.0007"),
            dec("0.0059"),
            tolerance_for(dec("0.0059")),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: true,
                balance_changed: true,
                holding_seconds: 0,
            },
        );
        assert_eq!(mover, DivergenceClass::WindowAlignment);
        assert!(!mover.is_finding());

        // Constant holder on the same clamped window: truncation cancels out of
        // the share, so nothing is explained away and this stays a finding.
        let holder = classify(
            dec("-0.0007"),
            dec("0.0059"),
            tolerance_for(dec("0.0059")),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: true,
                balance_changed: false,
                holding_seconds: 0,
            },
        );
        assert_eq!(holder, DivergenceClass::Unexplained);
    }

    #[test]
    fn cadence_bound_only_applies_to_movers() {
        // A constant holder is integrated identically however coarsely the
        // engine samples, so it earns no latitude at all.
        assert_eq!(cadence_bound(false, 200_000), Decimal::ZERO);
        assert_eq!(cadence_bound(true, 0), Decimal::ZERO);
        // The real case: 212,459 seconds held against a 7,200-second cadence.
        let bound = cadence_bound(true, 212_459);
        assert!(bound > dec("0.033") && bound < dec("0.035"), "{bound}");
        // A very brief holding cannot be resolved at all, and the bound caps.
        assert_eq!(cadence_bound(true, 1), Decimal::ONE);
    }

    #[test]
    fn a_movers_residual_is_cadence_but_a_holders_is_a_finding() {
        // Measured on a live campaign once the window was pinned to Merkl's
        // accrual cutoff: the one mover kept a 1.26% divergence against a
        // 3.39% bound from its 212,459-second holding.
        let anchor = good_anchor();
        let rules = plain_rules();
        let claimed = dec("0.00593827");
        let gap = claimed - dec("0.00601316");

        let mover = classify(
            gap,
            claimed,
            tolerance_for(claimed),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: false,
                balance_changed: true,
                holding_seconds: 212_459,
            },
        );
        assert_eq!(mover, DivergenceClass::ComputationCadence);
        assert!(!mover.is_finding());

        // The same gap from an address that never moved has no such excuse.
        let holder = classify(
            gap,
            claimed,
            tolerance_for(claimed),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: false,
                balance_changed: false,
                holding_seconds: 604_800,
            },
        );
        assert_eq!(holder, DivergenceClass::Unexplained);
    }

    #[test]
    fn a_gap_beyond_the_cadence_bound_stays_a_finding() {
        // Latitude is bounded, not unlimited: a mover diverging far more than
        // one recompute interval could explain is still a finding.
        let anchor = good_anchor();
        let rules = plain_rules();
        let claimed = dec("0.1");
        let class = classify(
            dec("-0.05"),
            claimed,
            tolerance_for(claimed),
            &DivergenceContext {
                anchor: Some(&anchor),
                rules: &rules,
                holds_directly: true,
                window_provisional: false,
                balance_changed: true,
                holding_seconds: 604_800,
            },
        );
        assert_eq!(class, DivergenceClass::Unexplained);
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
            WindowAlignment,
            ComputationCadence,
        ] {
            assert!(!class.is_finding(), "{class:?} must not be a finding");
        }
        assert!(Unexplained.is_finding());
    }
}
