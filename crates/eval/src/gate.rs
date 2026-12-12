//! The release gate: a classifier version ships only if it matches or beats
//! the last approved one on the same labels.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use paralens_findings::{Family, Producer, Subject};
use serde::{Deserialize, Serialize};

use crate::labels::Label;
use crate::score::{score, Ratio, Scorecard};

/// Design-doc Gate 1 accuracy target: 90% precision on at least 500 labels.
pub const GATE1_MIN_LABELS: usize = 500;
pub const GATE1_PRECISION: Ratio = Ratio { num: 9, den: 10 };

/// The last approved classifier's predictions, stored in `eval/baseline.json`.
///
/// Predictions are kept per subject rather than as a score, so the baseline
/// can be re-scored on today's labels: adding labels never makes the
/// comparison unfair to either side.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub producer: Option<Producer>,
    pub predictions: Vec<BaselineEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineEntry {
    pub chain_id: u64,
    pub address: alloy_primitives::Address,
    pub family: Family,
}

impl Baseline {
    /// Build a baseline from predictions, keeping only labelled subjects.
    #[must_use]
    pub fn from_predictions(
        producer: Producer,
        labels: &[Label],
        predictions: &BTreeMap<Subject, Family>,
    ) -> Self {
        let mut entries: Vec<BaselineEntry> = labels
            .iter()
            .filter_map(|l| {
                let family = *predictions.get(&l.subject())?;
                Some(BaselineEntry {
                    chain_id: l.chain_id,
                    address: l.address,
                    family,
                })
            })
            .collect();
        entries.sort_by_key(|e| (e.chain_id, e.address));
        Self {
            producer: Some(producer),
            predictions: entries,
        }
    }

    #[must_use]
    pub fn predictions(&self) -> BTreeMap<Subject, Family> {
        self.predictions
            .iter()
            .map(|e| {
                (
                    Subject {
                        chain_id: e.chain_id,
                        address: e.address,
                    },
                    e.family,
                )
            })
            .collect()
    }
}

/// The gate's verdict and the numbers behind it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateReport {
    pub producer: Producer,
    pub baseline_producer: Option<Producer>,
    pub current: Scorecard,
    pub baseline: Scorecard,
    /// Labelled subjects the baseline got right and the current version does not.
    pub regressions: Vec<Subject>,
    pub precision_dropped: bool,
}

impl GateReport {
    #[must_use]
    pub fn passed(&self) -> bool {
        self.regressions.is_empty() && !self.precision_dropped
    }

    /// Design-doc Gate 1 accuracy condition (informational: CI does not fail
    /// on it while the label set is being built).
    #[must_use]
    pub fn gate1_ready(&self) -> bool {
        self.current.labelled >= GATE1_MIN_LABELS
            && self
                .current
                .precision()
                .is_some_and(|p| p.at_least(GATE1_PRECISION))
    }

    /// A Markdown summary for pull requests and CI job summaries.
    #[must_use]
    pub fn markdown(&self) -> String {
        let pct = |r: Option<Ratio>| {
            r.map_or_else(
                || "n/a".to_string(),
                |r| format!("{:.1}% ({}/{})", r.percent(), r.num, r.den),
            )
        };
        let name = |p: Option<&Producer>| {
            p.map_or_else(
                || "none".to_string(),
                |p| format!("`{} {}`", p.job, p.version),
            )
        };
        let mut md = String::new();
        let verdict = if self.passed() { "passed" } else { "FAILED" };
        let _ = writeln!(md, "### Evaluation gate: {verdict}\n");
        let _ = writeln!(
            md,
            "| | {} (current) | {} (baseline) |\n|---|---|---|",
            name(Some(&self.producer)),
            name(self.baseline_producer.as_ref())
        );
        let _ = writeln!(
            md,
            "| Precision | {} | {} |",
            pct(self.current.precision()),
            pct(self.baseline.precision())
        );
        let _ = writeln!(
            md,
            "| Coverage | {} | {} |",
            pct(self.current.coverage()),
            pct(self.baseline.coverage())
        );
        let _ = writeln!(
            md,
            "| Labels | {} | {} |\n",
            self.current.labelled, self.baseline.labelled
        );

        if self.current.labelled == 0 {
            let _ = writeln!(
                md,
                "No labels yet, so the gate has nothing to check. Add labels under `eval/labels/` (see `eval/README.md`).\n"
            );
        }
        if self.precision_dropped {
            let _ = writeln!(
                md,
                "- Precision is lower than the baseline's on the same labels."
            );
        }
        for subject in &self.regressions {
            let _ = writeln!(
                md,
                "- Regression: chain {} `{}` was right in the baseline and is not now.",
                subject.chain_id, subject.address
            );
        }
        let _ = writeln!(
            md,
            "\nGate 1 accuracy (≥{} labels, ≥90% precision): {}.",
            GATE1_MIN_LABELS,
            if self.gate1_ready() { "met" } else { "not yet" }
        );
        if !self.current.misses.is_empty() {
            let _ = writeln!(
                md,
                "\n<details><summary>{} misses</summary>\n\n| chain | address | label | predicted |\n|---|---|---|---|",
                self.current.misses.len()
            );
            for miss in &self.current.misses {
                let _ = writeln!(
                    md,
                    "| {} | `{}` | {} | {} |",
                    miss.subject.chain_id,
                    miss.subject.address,
                    miss.expected,
                    miss.predicted.map_or("abstained".into(), |f| f.to_string())
                );
            }
            let _ = writeln!(md, "\n</details>");
        }
        md
    }
}

/// Compare current predictions with the baseline on the same labels.
#[must_use]
pub fn check(
    labels: &[Label],
    producer: Producer,
    current: &BTreeMap<Subject, Family>,
    baseline: &Baseline,
) -> GateReport {
    let base_predictions = baseline.predictions();
    let current_card = score(labels, current);
    let baseline_card = score(labels, &base_predictions);

    let regressions = labels
        .iter()
        .filter(|l| base_predictions.get(&l.subject()) == Some(&l.family))
        .filter(|l| current.get(&l.subject()) != Some(&l.family))
        .map(Label::subject)
        .collect();

    let precision_dropped = match (current_card.precision(), baseline_card.precision()) {
        (Some(now), Some(before)) => !now.at_least(before),
        (None, Some(_)) => true,
        (_, None) => false,
    };

    GateReport {
        producer,
        baseline_producer: baseline.producer.clone(),
        current: current_card,
        baseline: baseline_card,
        regressions,
        precision_dropped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::tests::{label, subject};

    fn producer(v: &str) -> Producer {
        Producer {
            job: "classify.rules".into(),
            version: v.into(),
        }
    }

    fn labels() -> Vec<Label> {
        vec![
            label(1, Family::Erc20Token),
            label(2, Family::MinimalProxy),
            label(3, Family::Erc721Collection),
        ]
    }

    fn baseline(predictions: &[(u8, Family)]) -> Baseline {
        let map = predictions.iter().map(|(n, f)| (subject(*n), *f)).collect();
        Baseline::from_predictions(producer("0.1.0"), &labels(), &map)
    }

    #[test]
    fn no_labels_and_no_baseline_passes() {
        let report = check(
            &[],
            producer("0.1.0"),
            &BTreeMap::new(),
            &Baseline::default(),
        );
        assert!(report.passed());
        assert!(!report.gate1_ready());
        assert!(report.markdown().contains("No labels yet"));
    }

    #[test]
    fn losing_a_correct_label_fails() {
        let base = baseline(&[(1, Family::Erc20Token), (2, Family::MinimalProxy)]);
        let current = BTreeMap::from([(subject(1), Family::Erc20Token)]);
        let report = check(&labels(), producer("0.2.0"), &current, &base);
        assert_eq!(report.regressions, vec![subject(2)]);
        assert!(!report.passed());
        assert!(report.markdown().contains("Regression"));
    }

    #[test]
    fn a_new_false_positive_fails_on_precision() {
        let base = baseline(&[(1, Family::Erc20Token)]);
        let current = BTreeMap::from([
            (subject(1), Family::Erc20Token),
            (subject(3), Family::Erc20Token),
        ]);
        let report = check(&labels(), producer("0.2.0"), &current, &base);
        assert!(report.regressions.is_empty());
        assert!(report.precision_dropped);
        assert!(!report.passed());
    }

    #[test]
    fn more_correct_coverage_passes() {
        let base = baseline(&[(1, Family::Erc20Token)]);
        let current = BTreeMap::from([
            (subject(1), Family::Erc20Token),
            (subject(2), Family::MinimalProxy),
        ]);
        let report = check(&labels(), producer("0.2.0"), &current, &base);
        assert!(report.passed(), "{}", report.markdown());
    }

    #[test]
    fn baseline_keeps_only_labelled_subjects() {
        let map = BTreeMap::from([
            (subject(1), Family::Erc20Token),
            (subject(42), Family::Erc20Token),
        ]);
        let base = Baseline::from_predictions(producer("0.1.0"), &labels(), &map);
        assert_eq!(base.predictions.len(), 1);
    }
}
