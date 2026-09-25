//! The analysis window.
//!
//! Merkl's per-recipient `amount` is cumulative to the latest published root,
//! while TVL history only extends as far as the last observation. For a live
//! campaign those are different intervals, and picking `[start, now]` would make
//! every run's answer — and its output hash — change by the hour.
//!
//! So the window is clamped to what has actually been observed, pinned into the
//! run record, and labelled [`Finality::Provisional`] when it stops short of the
//! campaign's declared end.

/// Whether the window covers the campaign's whole declared span.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Finality {
    /// The campaign has ended and observations cover it.
    Final,
    /// The window stops short of the campaign's end; figures will move.
    Provisional,
}

/// The interval a run's figures describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnalysisWindow {
    pub start: i64,
    pub end: i64,
    pub finality: Finality,
}

impl AnalysisWindow {
    /// Clamp a campaign's declared span to what has been observed.
    ///
    /// `latest_observation` is the newest TVL record's timestamp. When it falls
    /// before the campaign's end — or is missing entirely — the window is cut
    /// there and marked provisional.
    #[must_use]
    pub fn clamp(campaign_start: i64, campaign_end: i64, latest_observation: Option<i64>) -> Self {
        let end = match latest_observation {
            Some(observed) if observed < campaign_end => observed,
            Some(_) => campaign_end,
            None => campaign_start,
        };
        let end = end.max(campaign_start);
        let finality = if end >= campaign_end {
            Finality::Final
        } else {
            Finality::Provisional
        };
        Self {
            start: campaign_start,
            end,
            finality,
        }
    }

    #[must_use]
    pub fn duration_seconds(&self) -> i64 {
        (self.end - self.start).max(0)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.duration_seconds() == 0
    }

    /// Overlap of `[from, to]` with this window, in seconds. The weight a step
    /// contributes to a time integral.
    #[must_use]
    pub fn overlap_seconds(&self, from: i64, to: i64) -> i64 {
        (to.min(self.end) - from.max(self.start)).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_campaign_with_full_observations_is_final() {
        let window = AnalysisWindow::clamp(1_000, 2_000, Some(2_000));
        assert_eq!(window.end, 2_000);
        assert_eq!(window.finality, Finality::Final);
        assert_eq!(window.duration_seconds(), 1_000);
    }

    #[test]
    fn observations_past_the_end_do_not_extend_the_window() {
        let window = AnalysisWindow::clamp(1_000, 2_000, Some(9_999));
        assert_eq!(window.end, 2_000);
        assert_eq!(window.finality, Finality::Final);
    }

    #[test]
    fn a_live_campaign_is_clamped_and_provisional() {
        // This is what keeps `output_hash` stable: the window ends at the last
        // observation, not at "now".
        let window = AnalysisWindow::clamp(1_000, 5_000, Some(2_500));
        assert_eq!(window.end, 2_500);
        assert_eq!(window.finality, Finality::Provisional);
    }

    #[test]
    fn no_observations_yields_an_empty_provisional_window() {
        let window = AnalysisWindow::clamp(1_000, 5_000, None);
        assert!(window.is_empty());
        assert_eq!(window.finality, Finality::Provisional);
    }

    #[test]
    fn overlap_clamps_at_both_ends() {
        let window = AnalysisWindow::clamp(1_000, 2_000, Some(2_000));
        assert_eq!(window.overlap_seconds(0, 3_000), 1_000);
        assert_eq!(window.overlap_seconds(1_200, 1_500), 300);
        assert_eq!(window.overlap_seconds(0, 500), 0);
        assert_eq!(window.overlap_seconds(2_500, 3_000), 0);
        assert_eq!(window.overlap_seconds(1_800, 2_400), 200);
    }
}
