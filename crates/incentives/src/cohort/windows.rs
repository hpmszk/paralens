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

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).expect("decimal")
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
