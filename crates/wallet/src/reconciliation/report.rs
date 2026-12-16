//! Aggregated drift report — the prioritized backlog the harness hands you.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::drift::{Drift, DriftCause};

/// A run's worth of drift, with a per-cause histogram so the biggest class of
/// missing edge case is obvious at a glance.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DriftReport {
    /// Number of (subject, asset, block) cells checked.
    pub checked: usize,
    /// Cells that reconciled exactly (within epsilon).
    pub reconciled: usize,
    /// Cells that drifted.
    pub drift_count: usize,
    /// Count of drifts per cause (string keys for stable JSON).
    pub by_cause: BTreeMap<String, usize>,
    /// The drifts themselves, ranked largest-magnitude first.
    pub drifts: Vec<Drift>,
}

fn cause_key(cause: DriftCause) -> &'static str {
    match cause {
        DriftCause::UntracedNativeEth => "untraced_native_eth",
        DriftCause::RebaseSuspected => "rebase_suspected",
        DriftCause::FeeOnTransferSuspected => "fee_on_transfer_suspected",
        DriftCause::UnmodeledReceiptOrLp => "unmodeled_receipt_or_lp",
        DriftCause::Unknown => "unknown",
    }
}

impl DriftReport {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the outcome of reconciling one subject at one block: `checked` cells
    /// examined, of which `drifts` mismatched.
    pub fn record(&mut self, checked: usize, drifts: Vec<Drift>) {
        self.checked += checked;
        self.drift_count += drifts.len();
        self.reconciled += checked.saturating_sub(drifts.len());
        for d in &drifts {
            *self
                .by_cause
                .entry(cause_key(d.cause).to_string())
                .or_insert(0) += 1;
        }
        self.drifts.extend(drifts);
        self.drifts.sort_by_key(|d| std::cmp::Reverse(d.diff));
    }

    /// True when nothing drifted — the goal state.
    #[must_use]
    pub fn is_green(&self) -> bool {
        self.drift_count == 0
    }
}
