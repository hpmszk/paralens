//! Who actually responded to the incentive.

use rust_decimal::Decimal;

use crate::trust::MerklLineage;
use crate::trust::{Bound, Derived, Lineage};

/// How concentrated a campaign's rewards are across its recipients.
///
/// A campaign with 215 recipients and 10 that matter is not a campaign with 215
/// participants, and the recipient *count* — the number every dashboard
/// reports — actively misleads about that. These two figures say what the count
/// cannot.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Concentration {
    pub recipients: usize,
    /// Share of rewards held by the largest `n`, as a decimal string.
    pub top_n: usize,
    pub top_n_share: String,
    /// Herfindahl-Hirschman index over reward shares, 0–1.
    ///
    /// Reported beside `top_n_share` because the two fail differently: a top-10
    /// share is blind to how the remainder is distributed, while the HHI is
    /// blind to where the cut falls. `1` is a single recipient; `1/n` is
    /// perfectly even.
    pub hhi: String,
    /// Smallest number of recipients whose combined share reaches half the
    /// rewards.
    ///
    /// The least arbitrary of the three — it picks no `n` and assumes no
    /// distribution. "Ten addresses are half this program" is a fact about the
    /// program, not about the cut chosen to describe it.
    pub recipients_to_half: usize,
}

/// Compute concentration from reward shares.
///
/// `shares` need not be sorted and need not sum to exactly one — they are
/// normalized over their own total, so a truncated recipient set describes the
/// portion actually observed rather than silently under-reporting. The caller
/// is responsible for emitting a `RewardSetIncomplete` refusal in that case;
/// this function cannot tell a truncated set from a complete one.
///
/// Returns `None` when there are no positive shares: concentration over nothing
/// is not zero concentration, it is no measurement.
#[must_use]
pub fn concentration(shares: &[Decimal], top_n: usize) -> Option<Concentration> {
    let mut positive: Vec<Decimal> = shares
        .iter()
        .copied()
        .filter(|share| *share > Decimal::ZERO)
        .collect();
    if positive.is_empty() {
        return None;
    }
    let total: Decimal = positive.iter().copied().sum();
    if total <= Decimal::ZERO {
        return None;
    }

    // Descending, so the top-n slice and the half-point walk agree.
    positive.sort_by(|a, b| b.cmp(a));

    let normalized: Vec<Decimal> = positive
        .iter()
        .filter_map(|share| share.checked_div(total))
        .collect();
    if normalized.len() != positive.len() {
        return None;
    }

    let top_n_share: Decimal = normalized.iter().take(top_n).copied().sum();
    let hhi: Decimal = normalized
        .iter()
        .filter_map(|share| share.checked_mul(*share))
        .sum();

    let half = Decimal::from_str_exact("0.5").unwrap_or(Decimal::ZERO);
    let mut running = Decimal::ZERO;
    let mut recipients_to_half = normalized.len();
    for (index, share) in normalized.iter().enumerate() {
        running += *share;
        if running >= half {
            recipients_to_half = index + 1;
            break;
        }
    }

    Some(Concentration {
        recipients: positive.len(),
        top_n: top_n.min(normalized.len()),
        top_n_share: top_n_share.round_dp(6).normalize().to_string(),
        hhi: hhi.round_dp(6).normalize().to_string(),
        recipients_to_half,
    })
}

/// Wrap a concentration figure with its provenance.
///
/// Concentration is computed from Merkl's published reward amounts, so its
/// lineage is `trusted_merkl` and **invariant I8 forbids presenting it as
/// verification of Merkl**. It describes the distribution Merkl published; it
/// does not check it.
#[must_use]
pub fn attributed(value: Decimal, snapshot: crate::determinism::ContentId) -> Derived<Decimal> {
    Derived::bounded(value, Lineage::trusted_merkl(snapshot), Bound::Exact)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).expect("decimal")
    }

    #[test]
    fn an_empty_set_is_no_measurement_not_zero_concentration() {
        assert!(concentration(&[], 10).is_none());
        assert!(concentration(&[Decimal::ZERO, Decimal::ZERO], 10).is_none());
    }

    #[test]
    fn a_single_recipient_is_total_concentration() {
        let c = concentration(&[dec("1")], 10).expect("some");
        assert_eq!(c.recipients, 1);
        assert_eq!(c.top_n_share, "1");
        assert_eq!(c.hhi, "1");
        assert_eq!(c.recipients_to_half, 1);
    }

    #[test]
    fn an_even_split_has_hhi_one_over_n() {
        let shares = vec![dec("0.25"); 4];
        let c = concentration(&shares, 10).expect("some");
        assert_eq!(c.hhi, "0.25", "1/4");
        assert_eq!(c.recipients_to_half, 2);
    }

    #[test]
    fn the_measured_flagship_shape_reads_as_concentrated() {
        // 10 large recipients plus a long tail: the shape measured across the
        // Merkl market, where median top-10 share is ~93%.
        let mut shares = vec![dec("0.093"); 10];
        shares.extend(vec![dec("0.0014"); 50]);
        let c = concentration(&shares, 10).expect("some");
        assert_eq!(c.recipients, 60);
        assert!(
            c.top_n_share.starts_with("0.93"),
            "top-10 share {}",
            c.top_n_share
        );
        assert!(
            c.recipients_to_half <= 6,
            "half the program sits with {} recipients",
            c.recipients_to_half
        );
    }

    #[test]
    fn shares_are_normalized_over_their_own_total() {
        // A truncated recipient set describes the portion observed rather than
        // reporting an artificially low concentration.
        let c = concentration(&[dec("0.3"), dec("0.1")], 1).expect("some");
        assert_eq!(c.top_n_share, "0.75");
    }

    #[test]
    fn ordering_of_the_input_does_not_change_the_answer() {
        let ascending = concentration(&[dec("0.1"), dec("0.3"), dec("0.6")], 2).expect("some");
        let descending = concentration(&[dec("0.6"), dec("0.3"), dec("0.1")], 2).expect("some");
        assert_eq!(ascending, descending);
    }

    #[test]
    fn top_n_is_capped_at_the_recipient_count() {
        let c = concentration(&[dec("0.5"), dec("0.5")], 100).expect("some");
        assert_eq!(c.top_n, 2);
        assert_eq!(c.top_n_share, "1");
    }

    #[test]
    fn hhi_and_top_n_disagree_where_they_are_each_blind() {
        // Same top-2 share, very different tails. Reporting only one of the two
        // would call these distributions identical.
        let concentrated_tail =
            concentration(&[dec("0.4"), dec("0.4"), dec("0.2")], 2).expect("some");
        let mut even_tail = vec![dec("0.4"), dec("0.4")];
        even_tail.extend(vec![dec("0.01"); 20]);
        let even_tail = concentration(&even_tail, 2).expect("some");

        // Identical top-2 share; the tails are nothing alike. Reporting only
        // the top-N cut would call these two distributions the same program.
        assert_eq!(concentrated_tail.top_n_share, "0.8");
        assert_eq!(even_tail.top_n_share, "0.8");
        assert_eq!(concentrated_tail.hhi, "0.36");
        assert_eq!(even_tail.hhi, "0.322");
        assert_eq!(concentrated_tail.recipients, 3);
        assert_eq!(even_tail.recipients, 22);
    }
}
