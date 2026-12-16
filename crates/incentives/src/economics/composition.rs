//! What *kind* of capital a campaign's rewards sat on top of.
//!
//! The efficiency ratio answers "what did a dollar of independent capital
//! cost?". This answers the question a lending protocol asks next: **how much
//! of the headline position was independent capital at all?**
//!
//! A campaign can report $600M of TVL while the equity underneath it is $65M,
//! because the same dollar supplied, borrowed and re-supplied presents as a
//! larger position each time around the loop. That is not fraud and not
//! necessarily bad — but it is balance-sheet expansion rather than capital
//! formation, and a sponsor deciding whether to renew a $25M program is
//! entitled to know which one they bought.
//!
//! ## A projection, not a measurement
//!
//! Everything here is a pure function of a sealed run's own recipient rows. It
//! reads no chain state, consumes no snapshot, and introduces no input the run
//! did not already pin — so it is deliberately **not** a field on
//! [`crate::report::artifact::CampaignReport`]. Adding it there would put a
//! derived restatement inside the hash of the thing it restates, and would
//! leave every already-sealed run unable to show it. Computing it on read gives
//! the same answer for every run ever written.
//!
//! ## What it will not say
//!
//! Nothing here establishes that the borrowed portion was borrowed *in order
//! to* farm the campaign, or that the equity is not itself borrowed somewhere
//! this read cannot see. `independent_capital` is an upper bound for exactly
//! that reason, which makes the borrowed share a lower one: the real recursion
//! can only be greater than what is reported.

use rust_decimal::Decimal;

use crate::economics::efficiency::MIN_COVERAGE_FOR_EFFICIENCY;
use crate::report::artifact::{Coverage, MetricRow, RecipientRow};
use crate::trust::Bound;

/// The capital structure behind a campaign's measured positions.
///
/// Every figure is summed over the recipients whose chain state was actually
/// read — the same population the efficiency ratio describes, and the same
/// coverage floor gates both.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CapitalComposition {
    /// Recipients contributing to these sums.
    pub recipients: usize,
    /// Sum of campaign-scoped gross positions — the headline capital.
    pub gross: String,
    /// Sum of independent capital — the equity underneath it.
    pub equity: String,
    /// `gross - equity`: the portion of the headline position financed by debt.
    pub borrowed: String,
    /// `borrowed / gross`. 0 for an unlevered cohort, approaching 1 as the
    /// loop tightens.
    pub borrowed_share: String,
    /// `gross / equity`: one dollar of equity presents as this many dollars of
    /// position. `None` when equity is not positive, which is a refusal rather
    /// than an infinity.
    pub expansion_multiple: Option<String>,
    /// Equity sitting in positions below the thin health-factor threshold.
    /// `None` when no measured recipient reported a health factor.
    pub equity_at_risk: Option<String>,
    /// `equity_at_risk / equity`.
    pub equity_at_risk_share: Option<String>,
    /// Annualized spend per dollar of **gross** position, as a rate.
    ///
    /// The effective cost of capital divides spend by equity, which answers
    /// "what did independent capital cost?". A sponsor that set out to buy
    /// position — a campaign titled "looping required" — asks the other
    /// question, and without this figure the report can only answer the one
    /// they did not ask. Both use the same coverage-scaled spend, so the pair
    /// always satisfies `cost_per_position × expansion_multiple = cost`.
    /// `None` when the run published no spend.
    #[serde(default)]
    pub cost_per_position: Option<String>,
    /// Bound on `cost_per_position`: spend's bound over gross's, flipped.
    #[serde(default = "unknown_bound")]
    pub cost_per_position_bound: Bound,
    /// The bound these figures carry.
    ///
    /// Driven by `independent_capital`, which is structurally an upper bound —
    /// so `equity` is an upper bound and `borrowed`, `borrowed_share` and
    /// `expansion_multiple` are lower ones. Stated per field below.
    pub equity_bound: Bound,
    /// The bound on `borrowed`, `borrowed_share` and `expansion_multiple`.
    pub borrowed_bound: Bound,
    /// The bound on `gross`, combined across the rows it sums. Readers that
    /// show the headline position on its own need it; `borrowed_bound` already
    /// folds it in with equity's.
    #[serde(default = "unknown_bound")]
    pub gross_bound: Bound,
}

/// Compute the capital composition of a run's measured cohort.
///
/// Returns `None` when coverage is below [`MIN_COVERAGE_FOR_EFFICIENCY`] or no
/// recipient contributed both a gross and an equity reading — the same bar the
/// effective-cost figure clears, for the same reason. A composition derived
/// from a small slice of a heavily concentrated reward set describes that
/// slice, and this crate does not publish figures that describe their own
/// sample.
#[must_use]
pub fn capital_composition(
    recipients: &[RecipientRow],
    coverage: &Coverage,
    thin_threshold: Decimal,
    annualized_spend: Option<&MetricRow>,
) -> Option<CapitalComposition> {
    let measured_share = Decimal::from_str_exact(&coverage.reward_share_measured).ok()?;
    let floor = Decimal::from_str_exact(MIN_COVERAGE_FOR_EFFICIENCY).ok()?;
    if measured_share < floor || measured_share > Decimal::ONE {
        return None;
    }

    let mut gross = Decimal::ZERO;
    let mut equity = Decimal::ZERO;
    let mut equity_at_risk = Decimal::ZERO;
    let mut counted = 0usize;
    let mut any_health_factor = false;
    // Bounds accumulate across the sum rather than being asserted once: a
    // cohort where one row's gross was eligibility-gated is bounded differently
    // from one where none was.
    let mut gross_bound = Bound::Exact;
    let mut equity_bound = Bound::Exact;

    for row in recipients {
        // Both readings are required. A recipient with a gross but no equity
        // would inflate the borrowed share; one with equity but no gross would
        // deflate it. Neither is a cohort this function describes.
        let (Some(row_gross), Some(row_equity)) = (&row.campaign_gross, &row.independent_capital)
        else {
            continue;
        };
        let (Some(gross_value), Some(equity_value)) = (row_gross.decimal(), row_equity.decimal())
        else {
            continue;
        };

        gross += gross_value;
        equity += equity_value;
        gross_bound = gross_bound.combine(row_gross.bound);
        equity_bound = equity_bound.combine(row_equity.bound);
        counted += 1;

        if let Some(factor) = row
            .health_factor
            .as_deref()
            .and_then(|raw| Decimal::from_str_exact(raw).ok())
        {
            any_health_factor = true;
            if factor < thin_threshold {
                equity_at_risk += equity_value;
            }
        }
    }

    if counted == 0 || gross <= Decimal::ZERO {
        return None;
    }

    // equity is an upper bound, so gross - equity is a lower one.
    let borrowed = (gross - equity).max(Decimal::ZERO);
    let borrowed_share = borrowed.checked_div(gross)?;
    let borrowed_bound = Bound::combine(gross_bound, equity_bound.flip());

    let expansion_multiple = if equity > Decimal::ZERO {
        gross.checked_div(equity)
    } else {
        None
    };

    let (at_risk, at_risk_share) = if any_health_factor && equity > Decimal::ZERO {
        (
            Some(equity_at_risk.round_dp(2).normalize().to_string()),
            equity_at_risk
                .checked_div(equity)
                .map(|share| share.round_dp(6).normalize().to_string()),
        )
    } else {
        (None, None)
    };

    // Same scaling as `effective_cost_of_capital`, and the same cohort floor.
    // The floor is not optional here: a rate divided by one readable balance
    // sheet describes that address, and this shape was measured at 793% on
    // $173K — a program that is not functioning, not a mispriced one. The
    // equity cost refuses it in `run::derive`, so this must refuse it too, or
    // the pair disagrees about whether the campaign can be priced at all.
    let (cost_per_position, cost_per_position_bound) = annualized_spend
        .filter(|_| counted >= crate::economics::efficiency::MIN_MEASURED_RECIPIENTS)
        .and_then(|row| Some((row.decimal()?, row.bound)))
        .and_then(|(spend, bound)| {
            let rate = (spend * measured_share).checked_div(gross)?;
            Some((
                Some(rate.round_dp(6).normalize().to_string()),
                Bound::ratio(bound, gross_bound),
            ))
        })
        .unwrap_or((None, Bound::Unknown));

    Some(CapitalComposition {
        recipients: counted,
        gross: gross.round_dp(2).normalize().to_string(),
        equity: equity.round_dp(2).normalize().to_string(),
        borrowed: borrowed.round_dp(2).normalize().to_string(),
        borrowed_share: borrowed_share.round_dp(6).normalize().to_string(),
        expansion_multiple: expansion_multiple
            .map(|value| value.round_dp(4).normalize().to_string()),
        equity_at_risk: at_risk,
        equity_at_risk_share: at_risk_share,
        cost_per_position,
        cost_per_position_bound,
        equity_bound,
        borrowed_bound,
        gross_bound,
    })
}

fn unknown_bound() -> Bound {
    Bound::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economics::equity::AccountScope;
    use crate::report::artifact::MetricRow;
    use crate::trust::{Derived, Lineage};

    fn dec(text: &str) -> Decimal {
        Decimal::from_str_exact(text).expect("decimal")
    }

    fn coverage(share: &str) -> Coverage {
        Coverage {
            recipients_total: 10,
            recipients_measured: 5,
            reward_share_measured: share.to_string(),
            scope: AccountScope::WholeAccount,
        }
    }

    fn row(gross: &str, equity: &str, health: Option<&str>) -> RecipientRow {
        row_bounded(gross, equity, health, Bound::Exact, Bound::Exact)
    }

    fn row_bounded(
        gross: &str,
        equity: &str,
        health: Option<&str>,
        gross_bound: Bound,
        equity_bound: Bound,
    ) -> RecipientRow {
        RecipientRow {
            address: format!("0x{gross}{equity}"),
            reward_share: "0.1".into(),
            campaign_gross: Some(MetricRow::from_derived(Derived::bounded(
                dec(gross),
                Lineage::chain_state(1, 1),
                gross_bound,
            ))),
            account_gross: None,
            account_debt: None,
            leverage: None,
            health_factor: health.map(str::to_string),
            independent_capital: Some(MetricRow::from_derived(Derived::bounded(
                dec(equity),
                Lineage::chain_state(1, 1),
                equity_bound,
            ))),
            refusals: Vec::new(),
        }
    }

    #[test]
    fn an_unlevered_cohort_borrowed_nothing_and_expanded_by_one() {
        let rows = vec![row("1000", "1000", None), row("500", "500", None)];
        let composition =
            capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(composition.gross, "1500");
        assert_eq!(composition.equity, "1500");
        assert_eq!(composition.borrowed, "0");
        assert_eq!(composition.borrowed_share, "0");
        assert_eq!(composition.expansion_multiple.as_deref(), Some("1"));
    }

    #[test]
    fn the_flagship_shape_reads_as_recursive_expansion() {
        // The live Aave/USDe cohort: ~$600M of campaign gross standing on
        // ~$65M of equity. The headline is an order of magnitude larger than
        // the capital underneath it.
        let rows = vec![row("600000000", "65000000", None)];
        let composition =
            capital_composition(&rows, &coverage("0.997"), dec("1.05"), None).expect("composition");
        let expansion = dec(composition.expansion_multiple.as_deref().expect("multiple"));
        assert!(expansion > dec("9") && expansion < dec("10"), "{expansion}");
        let borrowed = dec(&composition.borrowed_share);
        assert!(borrowed > dec("0.89"), "{borrowed}");
    }

    #[test]
    fn equity_at_risk_counts_only_the_thin_positions() {
        let rows = vec![
            row("1000", "100", Some("1.0051")),
            row("1000", "300", Some("2.5")),
        ];
        let composition =
            capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(composition.equity_at_risk.as_deref(), Some("100"));
        assert_eq!(composition.equity_at_risk_share.as_deref(), Some("0.25"));
    }

    #[test]
    fn a_cohort_with_no_health_factors_reports_no_risk_rather_than_zero() {
        // Absence is not safety. A venue-scoped reader reports no factor at
        // all, and "0 equity at risk" would read as an all-clear.
        let rows = vec![row("1000", "500", None)];
        let composition =
            capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(composition.equity_at_risk, None);
        assert_eq!(composition.equity_at_risk_share, None);
    }

    #[test]
    fn coverage_below_the_floor_refuses_exactly_as_the_cost_figure_does() {
        // Same bar, same reason: rewards are concentrated enough that a small
        // slice describes the tail rather than the program.
        let rows = vec![row("1000", "100", None)];
        assert!(capital_composition(&rows, &coverage("0.051"), dec("1.05"), None).is_none());
        assert!(capital_composition(&rows, &coverage("0"), dec("1.05"), None).is_none());
        assert!(capital_composition(&rows, &coverage("0.51"), dec("1.05"), None).is_some());
    }

    #[test]
    fn a_recipient_missing_either_reading_is_excluded_not_treated_as_zero() {
        // A gross with no equity would read as fully borrowed; an equity with
        // no gross would read as fully independent. Both are wrong.
        let mut gross_only = row("1000", "500", None);
        gross_only.independent_capital = None;
        let mut equity_only = row("2000", "2000", None);
        equity_only.campaign_gross = None;

        let rows = vec![row("1000", "500", None), gross_only, equity_only];
        let composition =
            capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(composition.recipients, 1);
        assert_eq!(composition.gross, "1000");
        assert_eq!(composition.equity, "500");
    }

    #[test]
    fn an_upper_bounded_equity_makes_the_borrowed_share_a_lower_bound() {
        // The structural caveat: equity is an upper bound because it may itself
        // be borrowed out of view, so the real recursion can only be greater.
        let rows = vec![row_bounded("1000", "500", None, Bound::Exact, Bound::Upper)];
        let composition =
            capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(composition.equity_bound, Bound::Upper);
        assert_eq!(composition.borrowed_bound, Bound::Lower);
    }

    #[test]
    fn non_positive_equity_refuses_the_multiple_rather_than_dividing() {
        let rows = vec![row("1000", "0", None)];
        let composition =
            capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(composition.expansion_multiple, None);
        assert_eq!(composition.borrowed_share, "1");
    }

    #[test]
    fn a_cohort_with_nothing_readable_is_no_composition_at_all() {
        assert!(capital_composition(&[], &coverage("1"), dec("1.05"), None).is_none());
    }

    #[test]
    fn cost_per_position_uses_the_same_scaled_spend_as_the_equity_cost() {
        // The flagship Aave shape: ~$627.6M of position on ~$63.3M of equity,
        // $24.9M/yr spend, 99.7% coverage. Per dollar of equity that is
        // ~39.2%; per dollar of position it must be the same spend over gross.
        // Split across three addresses: the cohort floor below is not a
        // formality, and a one-row fixture would not reach the arithmetic.
        let rows = vec![
            row_bounded("209.2", "21.1", None, Bound::Lower, Bound::Upper),
            row_bounded("209.2", "21.1", None, Bound::Lower, Bound::Upper),
            row_bounded("209.2", "21.1", None, Bound::Lower, Bound::Upper),
        ];
        let spend =
            MetricRow::from_derived(Derived::exact(dec("24.9"), Lineage::chain_state(1, 1)));
        let c = capital_composition(&rows, &coverage("0.997"), dec("1.05"), Some(&spend))
            .expect("composition");
        let rate = dec(c.cost_per_position.as_deref().expect("rate"));
        assert_eq!(
            rate,
            (dec("24.9") * dec("0.997") / dec("627.6")).round_dp(6)
        );
        // A lower-bounded gross in the denominator makes the rate a ceiling.
        assert_eq!(c.cost_per_position_bound, Bound::Upper);
        // cost_per_position × expansion = spend·coverage / equity.
        let expansion = dec(c.expansion_multiple.as_deref().expect("multiple"));
        let equity_cost = dec("24.9") * dec("0.997") / dec("63.3");
        assert!((rate * expansion - equity_cost).abs() < dec("0.0001"));
    }

    #[test]
    fn a_cohort_below_the_floor_publishes_no_cost_per_position() {
        // The live HYBOND shape: one readable address, 86.8% of the rewards, a
        // $173K position. `effective_cost_of_capital` is refused there with
        // `insufficient_cohort`; this rate divides the same spend by the same
        // single balance sheet and must be refused with it, not published as
        // 793%.
        let one = vec![row("0.172544", "0.172544", None)];
        let spend =
            MetricRow::from_derived(Derived::exact(dec("1.368"), Lineage::chain_state(1, 1)));
        let c = capital_composition(&one, &coverage("0.8675"), dec("1.05"), Some(&spend))
            .expect("composition still describes the position it read");
        assert_eq!(
            c.cost_per_position, None,
            "a rate from one balance sheet is a refusal, not a number"
        );
        assert_eq!(c.cost_per_position_bound, Bound::Unknown);

        let two = vec![row("100", "10", None), row("200", "20", None)];
        assert_eq!(
            capital_composition(&two, &coverage("1"), dec("1.05"), Some(&spend))
                .expect("composition")
                .cost_per_position,
            None,
            "two is still below the floor of three"
        );

        let three = vec![
            row("100", "10", None),
            row("200", "20", None),
            row("300", "30", None),
        ];
        assert!(
            capital_composition(&three, &coverage("1"), dec("1.05"), Some(&spend))
                .expect("composition")
                .cost_per_position
                .is_some(),
            "at the floor the rate describes a cohort and is published"
        );
    }

    #[test]
    fn no_spend_means_no_cost_per_position() {
        let rows = vec![
            row("100", "10", None),
            row("200", "20", None),
            row("300", "30", None),
        ];
        let c = capital_composition(&rows, &coverage("1"), dec("1.05"), None).expect("composition");
        assert_eq!(c.cost_per_position, None);
        assert_eq!(c.cost_per_position_bound, Bound::Unknown);
    }
}
