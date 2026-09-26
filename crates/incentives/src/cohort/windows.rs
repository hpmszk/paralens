//! Before, during, after.
//!
//! ## Why the baseline exists
//!
//! Every interesting question about an incentive program is comparative.
//! "Rewards concentrate in ten wallets" and "health factors sit at 1.02" are
//! *observations* — they need only correct measurement. "The program induced
//! looping" is a **causal claim**, and without something to compare against it
//! is indistinguishable from "these ten addresses were always levered loopers
//! and would have been anyway".
//!
//! The arithmetic side of this crate has a tolerance; the behavioral side needs
//! the same discipline, and this is it. A baseline window of equal length
//! immediately before the campaign, and a post window immediately after, make
//! *changed versus baseline* a measurement. They do not make *caused by* one —
//! nothing here controls for what else happened in those intervals, and the
//! vocabulary below is deliberately built so that no caller can accidentally
//! write "caused".
//!
//! ## What a comparison here can and cannot support
//!
//! | Sayable | Not sayable |
//! |---|---|
//! | "Position was 3× larger during than before" | "The incentive tripled the position" |
//! | "80% of peak exposure was gone 48h after the end" | "The incentive bought only temporary capital" |
//! | "This address held no position before the campaign" | "This address entered because of the campaign" |
//!
//! The left column is what [`CohortWindows`] and [`WindowComparison`] produce.
//! The right column is the reader's inference, and the report's job is to make
//! the distinction visible rather than to make it for them.

use crate::campaign::window::{AnalysisWindow, Finality};

/// Seconds after a campaign's end at which retention is measured.
///
/// 48h is a convention, not a discovery: long enough that unwinding is
/// deliberate rather than mechanical, short enough to attribute to the
/// campaign's end rather than to the following week's market. It is reported
/// alongside every retention figure so the choice is visible.
pub const RETENTION_HORIZON_SECONDS: i64 = 48 * 60 * 60;

/// The three intervals a cohort is measured over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CohortWindows {
    /// Equal-length interval immediately before the campaign.
    pub baseline: AnalysisWindow,
    /// The campaign itself, as the run already clamped it.
    pub campaign: AnalysisWindow,
    /// [`RETENTION_HORIZON_SECONDS`] immediately after the campaign window.
    pub post: AnalysisWindow,
}

impl CohortWindows {
    /// Build the three windows around an already-clamped campaign window.
    ///
    /// The baseline is the **same length** as the campaign, because a shorter
    /// one would make "larger during than before" partly an artifact of
    /// measuring for longer. Returns `None` for an empty campaign window: there
    /// is nothing to compare against zero elapsed time.
    ///
    /// `now` bounds the post window. A campaign that ended less than
    /// [`RETENTION_HORIZON_SECONDS`] ago yields a **provisional** post window,
    /// and a retention figure read from it will move — which is why
    /// [`Self::retention_is_final`] exists and why callers must check it before
    /// publishing one.
    #[must_use]
    pub fn around(campaign: AnalysisWindow, now: i64) -> Option<Self> {
        let span = campaign.duration_seconds();
        if span <= 0 {
            return None;
        }

        let baseline = AnalysisWindow {
            start: campaign.start.saturating_sub(span),
            end: campaign.start,
            // The baseline is behind the campaign, so it is observed whenever
            // the campaign window is; its finality is its own, not inherited.
            finality: Finality::Final,
        };

        let post_end_wanted = campaign.end.saturating_add(RETENTION_HORIZON_SECONDS);
        let post_end = post_end_wanted.min(now).max(campaign.end);
        let post = AnalysisWindow {
            start: campaign.end,
            end: post_end,
            finality: if post_end >= post_end_wanted {
                Finality::Final
            } else {
                Finality::Provisional
            },
        };

        Some(Self {
            baseline,
            campaign,
            post,
        })
    }

    /// Whether a retention figure from these windows is stable.
    ///
    /// False when the campaign itself is still provisional, or when the post
    /// window has not yet run its full horizon. Publishing a retention number
    /// in either case would report a figure that moves by the hour.
    #[must_use]
    pub fn retention_is_final(&self) -> bool {
        self.campaign.finality == Finality::Final && self.post.finality == Finality::Final
    }
}

/// Timestamps at which to sample a quantity across `window` when it can only be
/// read at points, never reconstructed from events.
///
/// The midpoints of `n` equal slices: the midpoint rule, whose mean is the
/// standard point estimate of a time-weighted average. It samples no endpoint,
/// because both ends of a window are where a position is most likely to be
/// changing — entering at the start, leaving at the end — and a sample taken
/// exactly there would weight a transition as if it lasted a whole slice.
///
/// A zero-length window yields `n` copies of its instant, and `n` of zero is
/// read as one: an empty sample set is no measurement, not a mean of zero.
#[must_use]
pub fn sample_times(window: &AnalysisWindow, n: usize) -> Vec<i64> {
    let n = n.max(1);
    let span = i128::from(window.end.saturating_sub(window.start).max(0));
    let slices = n as i128;
    (0..slices)
        .map(|index| {
            // (2i + 1) / 2n of the span, in i128 so a long window cannot overflow.
            let offset = span * (2 * index + 1) / (2 * slices);
            window.start.saturating_add(offset as i64)
        })
        .collect()
}

/// How a per-address quantity changed across the three windows.
///
/// Deliberately named for *measurement*, not for cause: `during_vs_baseline` is
/// a ratio between two observations, and calling it something like
/// `incentive_effect` would embed a conclusion the data does not carry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WindowComparison {
    pub baseline: String,
    pub during: String,
    pub post: String,
    /// `during / baseline`, or `None` when the baseline is zero — an address
    /// that held nothing before has no ratio, and reporting an infinity or a
    /// zero would both be wrong.
    pub during_vs_baseline: Option<String>,
    /// `post / during`, the share of campaign-period exposure still present at
    /// the retention horizon.
    pub retained_vs_during: Option<String>,
    /// True when the address held nothing at all in the baseline window.
    ///
    /// The single most useful behavioral fact available, and the one with no
    /// ratio: capital that was not there before is new *to this venue*, though
    /// not necessarily new to the chain.
    pub absent_in_baseline: bool,
}

impl WindowComparison {
    /// Build a comparison from three measured quantities in the same units.
    ///
    /// The caller must ensure all three are the same asset and the same scale —
    /// this type has no way to check it, and a ratio between different
    /// denominations is meaningless rather than merely imprecise.
    #[must_use]
    pub fn new(
        baseline: rust_decimal::Decimal,
        during: rust_decimal::Decimal,
        post: rust_decimal::Decimal,
    ) -> Self {
        let ratio = |numerator: rust_decimal::Decimal, denominator: rust_decimal::Decimal| {
            (denominator > rust_decimal::Decimal::ZERO)
                .then(|| numerator.checked_div(denominator))
                .flatten()
                .map(|value| value.round_dp(6).normalize().to_string())
        };
        Self {
            baseline: baseline.normalize().to_string(),
            during: during.normalize().to_string(),
            post: post.normalize().to_string(),
            during_vs_baseline: ratio(during, baseline),
            retained_vs_during: ratio(post, during),
            absent_in_baseline: baseline <= rust_decimal::Decimal::ZERO,
        }
    }
}

/// Ratio scale for the `U256` path. Six places matches what the decimal path
/// rounds to, so both constructors report the same precision.
const RATIO_SCALE: u64 = 1_000_000;

impl WindowComparison {
    /// Build a comparison from three time-weighted balances in base units.
    ///
    /// Balances are kept in `U256` and the ratios are computed as scaled `U256`
    /// division, for the same reason verify mode does it: a real holding
    /// (~4.2e25 base units) integrated over a week exceeds `Decimal`'s 96-bit
    /// ceiling, and a conversion that silently failed would report "held
    /// nothing" rather than "could not compute". Only the small quotient ever
    /// becomes a decimal string.
    #[must_use]
    pub fn from_u256(
        baseline: alloy_primitives::U256,
        during: alloy_primitives::U256,
        post: alloy_primitives::U256,
    ) -> Self {
        use alloy_primitives::U256;

        let ratio = |numerator: U256, denominator: U256| -> Option<String> {
            if denominator.is_zero() {
                return None;
            }
            let scaled = numerator.checked_mul(U256::from(RATIO_SCALE))? / denominator;
            let raw: u128 = scaled.try_into().ok()?;
            let whole = raw / u128::from(RATIO_SCALE);
            let frac = raw % u128::from(RATIO_SCALE);
            let text = if frac == 0 {
                whole.to_string()
            } else {
                format!("{whole}.{frac:06}")
                    .trim_end_matches('0')
                    .to_string()
            };
            Some(text)
        };

        Self {
            baseline: baseline.to_string(),
            during: during.to_string(),
            post: post.to_string(),
            during_vs_baseline: ratio(during, baseline),
            retained_vs_during: ratio(post, during),
            absent_in_baseline: baseline.is_zero(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).expect("decimal")
    }

    #[test]
    fn samples_sit_at_slice_midpoints_and_never_on_an_endpoint() {
        let window = campaign(1000, 2000);
        assert_eq!(sample_times(&window, 4), vec![1125, 1375, 1625, 1875]);
        let times = sample_times(&window, 8);
        assert_eq!(times.len(), 8);
        assert!(times.iter().all(|t| *t > 1000 && *t < 2000));
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_zero_length_window_samples_its_instant_and_zero_samples_means_one() {
        let window = campaign(5, 5);
        assert_eq!(sample_times(&window, 3), vec![5, 5, 5]);
        assert_eq!(sample_times(&campaign(0, 10), 0), vec![5]);
    }

    #[test]
    fn a_week_long_window_samples_without_overflow() {
        let window = campaign(1_789_084_800, 1_789_689_600);
        let times = sample_times(&window, 8);
        assert_eq!(times[0], 1_789_084_800 + 604_800 / 16);
        assert_eq!(times[7], 1_789_084_800 + 604_800 * 15 / 16);
    }

    fn campaign(start: i64, end: i64) -> AnalysisWindow {
        AnalysisWindow {
            start,
            end,
            finality: Finality::Final,
        }
    }

    #[test]
    fn the_baseline_is_the_same_length_as_the_campaign() {
        // A shorter baseline would make "larger during" partly an artifact of
        // measuring the campaign for longer.
        let w = CohortWindows::around(campaign(10_000, 17_000), 99_999).expect("windows");
        assert_eq!(w.baseline.duration_seconds(), w.campaign.duration_seconds());
        assert_eq!(w.baseline.end, w.campaign.start);
        assert_eq!(w.baseline.start, 3_000);
    }

    #[test]
    fn an_empty_campaign_window_yields_no_comparison() {
        assert!(CohortWindows::around(campaign(10_000, 10_000), 99_999).is_none());
    }

    #[test]
    fn a_full_horizon_makes_retention_final() {
        let w = CohortWindows::around(campaign(10_000, 17_000), 17_000 + RETENTION_HORIZON_SECONDS)
            .expect("windows");
        assert_eq!(w.post.finality, Finality::Final);
        assert!(w.retention_is_final());
    }

    #[test]
    fn a_campaign_that_just_ended_has_a_provisional_post_window() {
        // Publishing retention here would report a number that moves hourly.
        let w = CohortWindows::around(campaign(10_000, 17_000), 17_001).expect("windows");
        assert_eq!(w.post.finality, Finality::Provisional);
        assert!(!w.retention_is_final());
    }

    #[test]
    fn a_provisional_campaign_never_yields_final_retention() {
        let live = AnalysisWindow {
            start: 10_000,
            end: 17_000,
            finality: Finality::Provisional,
        };
        let w = CohortWindows::around(live, 99_999_999).expect("windows");
        assert_eq!(w.post.finality, Finality::Final, "the horizon has elapsed");
        assert!(
            !w.retention_is_final(),
            "but the campaign figure itself is still moving"
        );
    }

    #[test]
    fn a_position_that_tripled_reports_the_ratio_and_not_a_cause() {
        let c = WindowComparison::new(dec("100"), dec("300"), dec("60"));
        assert_eq!(c.during_vs_baseline.as_deref(), Some("3"));
        assert_eq!(c.retained_vs_during.as_deref(), Some("0.2"));
        assert!(!c.absent_in_baseline);
    }

    #[test]
    fn an_address_absent_before_has_no_ratio_rather_than_an_infinity() {
        let c = WindowComparison::new(Decimal::ZERO, dec("500"), dec("500"));
        assert!(c.absent_in_baseline);
        assert_eq!(
            c.during_vs_baseline, None,
            "no ratio exists against a zero baseline"
        );
        assert_eq!(c.retained_vs_during.as_deref(), Some("1"));
    }

    #[test]
    fn capital_fully_withdrawn_after_the_campaign_retains_nothing() {
        let c = WindowComparison::new(dec("10"), dec("1000"), Decimal::ZERO);
        assert_eq!(c.retained_vs_during.as_deref(), Some("0"));
        assert_eq!(c.during_vs_baseline.as_deref(), Some("100"));
    }

    #[test]
    fn an_unchanged_position_reads_as_unchanged() {
        let c = WindowComparison::new(dec("500"), dec("500"), dec("500"));
        assert_eq!(c.during_vs_baseline.as_deref(), Some("1"));
        assert_eq!(c.retained_vs_during.as_deref(), Some("1"));
        assert!(!c.absent_in_baseline);
    }
}

#[cfg(test)]
mod u256_tests {
    use super::*;
    use alloy_primitives::U256;

    #[test]
    fn the_u256_path_agrees_with_the_decimal_one_on_small_numbers() {
        let a = WindowComparison::new(
            rust_decimal::Decimal::from(100),
            rust_decimal::Decimal::from(300),
            rust_decimal::Decimal::from(60),
        );
        let b = WindowComparison::from_u256(U256::from(100), U256::from(300), U256::from(60));
        assert_eq!(a.during_vs_baseline, b.during_vs_baseline);
        assert_eq!(a.retained_vs_during, b.retained_vs_during);
        assert_eq!(a.absent_in_baseline, b.absent_in_baseline);
    }

    #[test]
    fn a_holding_that_overflows_a_decimal_still_produces_a_ratio() {
        // ~4.2e25 base units integrated over a week is the case that overflowed
        // `Decimal` in verify mode. Both balances are far past the 96-bit
        // ceiling; the ratio between them is 2.
        let during = U256::from(42u64) * U256::from(10u64).pow(U256::from(30u64));
        let baseline = U256::from(21u64) * U256::from(10u64).pow(U256::from(30u64));
        let c = WindowComparison::from_u256(baseline, during, U256::ZERO);
        assert_eq!(c.during_vs_baseline.as_deref(), Some("2"));
        assert_eq!(c.retained_vs_during.as_deref(), Some("0"));
        assert!(!c.absent_in_baseline);
    }

    #[test]
    fn a_fractional_ratio_keeps_six_places_and_trims_trailing_zeros() {
        let c = WindowComparison::from_u256(U256::from(8), U256::from(3), U256::ZERO);
        assert_eq!(c.during_vs_baseline.as_deref(), Some("0.375"));
    }

    #[test]
    fn an_absent_baseline_has_no_ratio_in_the_u256_path_either() {
        let c = WindowComparison::from_u256(U256::ZERO, U256::from(500), U256::from(500));
        assert!(c.absent_in_baseline);
        assert_eq!(c.during_vs_baseline, None);
        assert_eq!(c.retained_vs_during.as_deref(), Some("1"));
    }

    #[test]
    fn raw_balances_round_trip_exactly_without_a_decimal() {
        // 1e30 base units is past any real token balance and far past
        // `Decimal`'s ceiling; the raw figures must survive verbatim.
        let big = U256::from(10u64).pow(U256::from(30u64));
        let c = WindowComparison::from_u256(big, big, big);
        assert_eq!(c.baseline, big.to_string());
        assert_eq!(c.during, big.to_string());
        assert_eq!(c.during_vs_baseline.as_deref(), Some("1"));
    }

    #[test]
    fn a_balance_too_large_to_scale_refuses_the_ratio_rather_than_wrapping() {
        // The ratio needs `numerator * 1e6`, so a balance within a factor of
        // 1e6 of `U256::MAX` cannot be scaled. No real token balance comes
        // close, but a wrapped ratio would be indistinguishable from a real
        // one, so the overflow refuses. The raw balances are still reported.
        let absurd = U256::MAX / U256::from(3u64);
        let c = WindowComparison::from_u256(absurd, absurd, absurd);
        assert_eq!(c.baseline, absurd.to_string());
        assert_eq!(
            c.during_vs_baseline, None,
            "an unscalable ratio is withheld, not wrapped"
        );
    }
}
