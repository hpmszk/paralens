//! Scoring one set of predictions against the labels.

use std::collections::BTreeMap;

use paralens_findings::{Family, Subject};
use serde::{Deserialize, Serialize};

use crate::labels::Label;

/// Per-family counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Labels of this family.
    pub labelled: usize,
    /// Predictions of this family on labelled subjects.
    pub predicted: usize,
    /// Predictions of this family that match the label.
    pub correct: usize,
}

/// A labelled subject the predictions got wrong or left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Miss {
    pub subject: Subject,
    pub expected: Family,
    /// `None` when the classifier abstained.
    pub predicted: Option<Family>,
}

/// Precision, coverage and misses of one prediction set on one label set.
///
/// Counts are integers and ratios are computed on demand, so comparisons are
/// exact. Predictions on unlabelled subjects are ignored; [`Family::Unknown`]
/// predictions count as abstentions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scorecard {
    pub labelled: usize,
    pub predicted: usize,
    pub correct: usize,
    pub per_family: BTreeMap<Family, Counts>,
    pub misses: Vec<Miss>,
}

/// A ratio kept as integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratio {
    pub num: usize,
    pub den: usize,
}

impl Ratio {
    /// `None` when the denominator is zero.
    #[must_use]
    pub fn new(num: usize, den: usize) -> Option<Self> {
        (den > 0).then_some(Self { num, den })
    }

    /// `self >= other`, exactly.
    #[must_use]
    pub fn at_least(self, other: Ratio) -> bool {
        (self.num as u128) * (other.den as u128) >= (other.num as u128) * (self.den as u128)
    }

    #[must_use]
    pub fn percent(self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let p = self.num as f64 * 100.0 / self.den as f64;
        p
    }
}

impl Scorecard {
    /// Correct over predicted. `None` when nothing was predicted.
    #[must_use]
    pub fn precision(&self) -> Option<Ratio> {
        Ratio::new(self.correct, self.predicted)
    }

    /// Predicted over labelled. `None` when nothing is labelled.
    #[must_use]
    pub fn coverage(&self) -> Option<Ratio> {
        Ratio::new(self.predicted, self.labelled)
    }
}

/// Score `predictions` against `labels`.
#[must_use]
pub fn score(labels: &[Label], predictions: &BTreeMap<Subject, Family>) -> Scorecard {
    let mut card = Scorecard {
        labelled: labels.len(),
        ..Scorecard::default()
    };
    for label in labels {
        let subject = label.subject();
        card.per_family.entry(label.family).or_default().labelled += 1;
        let predicted = predictions
            .get(&subject)
            .copied()
            .filter(|f| *f != Family::Unknown);
        match predicted {
            Some(family) => {
                card.predicted += 1;
                card.per_family.entry(family).or_default().predicted += 1;
                if family == label.family {
                    card.correct += 1;
                    card.per_family.entry(family).or_default().correct += 1;
                } else {
                    card.misses.push(Miss {
                        subject,
                        expected: label.family,
                        predicted: Some(family),
                    });
                }
            }
            None => card.misses.push(Miss {
                subject,
                expected: label.family,
                predicted: None,
            }),
        }
    }
    card.misses.sort_by_key(|m| m.subject);
    card
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloy_primitives::Address;

    pub fn label(n: u8, family: Family) -> Label {
        Label {
            chain_id: 1,
            address: Address::with_last_byte(n),
            family,
            labeller: "t".into(),
            note: "test".into(),
        }
    }

    pub fn subject(n: u8) -> Subject {
        label(n, Family::Unknown).subject()
    }

    #[test]
    fn counts_correct_wrong_and_abstained() {
        let labels = [
            label(1, Family::Erc20Token),
            label(2, Family::Erc20Token),
            label(3, Family::MinimalProxy),
        ];
        let predictions = BTreeMap::from([
            (subject(1), Family::Erc20Token),
            (subject(2), Family::Erc721Collection),
            (subject(9), Family::Erc20Token), // unlabelled: ignored
        ]);
        let card = score(&labels, &predictions);
        assert_eq!((card.labelled, card.predicted, card.correct), (3, 2, 1));
        assert_eq!(card.precision(), Ratio::new(1, 2));
        assert_eq!(card.coverage(), Ratio::new(2, 3));
        assert_eq!(card.misses.len(), 2);
        assert_eq!(card.misses[1].predicted, None);
        assert_eq!(card.per_family[&Family::Erc721Collection].predicted, 1);
    }

    #[test]
    fn unknown_is_an_abstention() {
        let labels = [label(1, Family::Unknown)];
        let predictions = BTreeMap::from([(subject(1), Family::Unknown)]);
        let card = score(&labels, &predictions);
        assert_eq!(card.predicted, 0);
        assert_eq!(card.precision(), None);
    }

    #[test]
    fn ratios_compare_exactly() {
        let two_thirds = Ratio::new(2, 3).unwrap();
        let four_sixths = Ratio::new(4, 6).unwrap();
        assert!(two_thirds.at_least(four_sixths) && four_sixths.at_least(two_thirds));
        assert!(!Ratio::new(1, 2).unwrap().at_least(two_thirds));
    }
}
