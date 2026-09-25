//! Cost per dollar of independent capital.

use rust_decimal::Decimal;

use crate::campaign::window::AnalysisWindow;
use crate::trust::{Bound, Derived, Lineage};

/// Seconds in a 365-day year, for annualizing a window's spend.
pub const SECONDS_PER_YEAR: i64 = 365 * 24 * 60 * 60;

/// Relative tolerance when reconciling budget-derived spend against the daily
/// rewards Merkl reports. Dynamic target-APR emission makes the two diverge;
/// beyond this the budget figure is not usable.
pub const SPEND_RECONCILE_TOLERANCE: &str = "0.25";

/// Annualize a campaign's spend over the analysed window.
///
/// `spend` is the USD value actually emitted across `window`. Returns `None`
/// when the window is empty, because a rate over zero time is not a number.
#[must_use]
pub fn annualize(spend: Decimal, window: &AnalysisWindow) -> Option<Decimal> {
    let seconds = window.duration_seconds();
    if seconds <= 0 {
        return None;
    }
    spend
        .checked_mul(Decimal::from(SECONDS_PER_YEAR))?
        .checked_div(Decimal::from(seconds))
}

/// Whether budget-derived spend agrees with Merkl's reported daily rewards.
///
/// Under dynamic target-APR emission the realised spend tracks TVL rather than
/// the budget, so `budget / window` overstates it. Disagreement beyond
/// [`SPEND_RECONCILE_TOLERANCE`] means the budget figure must not be used.
#[must_use]
pub fn spend_reconciles(budget_daily: Decimal, reported_daily: Decimal) -> bool {
    if reported_daily <= Decimal::ZERO {
        // Nothing to reconcile against; treat as unreconciled rather than
        // silently accepting the budget figure.
        return false;
    }
    let tolerance = Decimal::from_str_exact(SPEND_RECONCILE_TOLERANCE).unwrap_or(Decimal::ONE);
    let difference = (budget_daily - reported_daily).abs();
    difference
        .checked_div(reported_daily)
        .is_some_and(|relative| relative <= tolerance)
}

/// Minimum share of a campaign's rewards that must be covered by measured
/// recipients before an effective-cost figure is reported at all.
///
/// Scaling the spend to the measured cohort (below) makes the ratio coherent,
/// but coherent is not the same as representative. Rewards in this market are
/// heavily concentrated — median top-10 share around 93% — so a sample covering
/// a small slice of them is a sample of the tail, and the tail's capital
/// structure says nothing about the program. Measured live: a run covering 5.1%
/// of one campaign's rewards produced an effective cost 19x its true value
/// before the scaling existed, and a run covering ~0% produced 1.5e18.
///
/// Half is a deliberately low bar. It is not "most of the program"; it is
/// "enough that the figure is not dominated by whoever happened to be readable".
pub const MIN_COVERAGE_FOR_EFFICIENCY: &str = "0.5";

/// Minimum recipients whose position was actually read before an
/// effective-cost figure is reported.
///
/// The coverage floor asks what *share* of the rewards was measured. This asks
/// whether anyone besides one address was. The two fail independently: a
/// campaign with three recipients, one readable, holding 87% of the rewards
/// clears the coverage bar comfortably and still produces a ratio that
/// describes a single balance sheet — measured live at **801%**, on $173K of
/// capital, which is not a mispriced program but a program that is not
/// functioning.
///
/// Three is deliberately low. Every campaign in this market that prices
/// legitimately measures at least eleven; the bar exists to exclude one and two,
/// not to demand a sample.
pub const MIN_MEASURED_RECIPIENTS: usize = 3;

/// Effective cost of capital: annualized spend per dollar of independent
/// capital, expressed as a rate (0.46 == 46% APR).
///
/// Takes an **already time-weighted** independent capital figure and does not
/// average it again — the window weighting happens once, upstream.
///
/// ## The two populations must match
///
/// `independent_capital` is summed over the recipients whose chain state was
/// actually read, while `annualized_spend` covers the **whole** campaign. Those
/// are different populations, and dividing one by the other inflates the ratio
/// by `1 / coverage` — silently, and worse the less was measured.
///
/// `measured_reward_share` is what reconciles them: it is the share of rewards
/// held by the measured recipients, and since reward share is exactly what
/// determines a recipient's slice of the spend, scaling by it yields the spend
/// that bought the capital in the denominator. The result is the cost per
/// dollar of independent capital **among the measured cohort**, which is a
/// statement about a population the run actually observed.
///
/// Returns `None` when capital is not positive, when coverage is below
/// [`MIN_COVERAGE_FOR_EFFICIENCY`], or when the share is not a fraction — each
/// a refusal rather than a number nobody can defend.
#[must_use]
pub fn effective_cost_of_capital(
    annualized_spend: Derived<Decimal>,
    independent_capital: Derived<Decimal>,
    measured_reward_share: Decimal,
) -> Option<Derived<Decimal>> {
    if *independent_capital.value() <= Decimal::ZERO {
        return None;
    }
    let floor = Decimal::from_str_exact(MIN_COVERAGE_FOR_EFFICIENCY).ok()?;
    if measured_reward_share < floor || measured_reward_share > Decimal::ONE {
        return None;
    }
    let annualized_spend =
        annualized_spend.map(Bound::Exact, |spend| spend * measured_reward_share);
    let (spend, spend_lineage, spend_bound) = annualized_spend.parts();
    let (capital, capital_lineage, capital_bound) = independent_capital.parts();
    let ratio = spend.checked_div(capital)?;
    Some(Derived::bounded(
        ratio,
        Lineage::merged(&spend_lineage, &capital_lineage),
        Bound::ratio(spend_bound, capital_bound),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(seconds: i64) -> AnalysisWindow {
        AnalysisWindow::clamp(0, seconds, Some(seconds))
    }

    fn dec(text: &str) -> Decimal {
        Decimal::from_str_exact(text).expect("decimal")
    }

    #[test]
    fn annualizes_a_weekly_budget() {
        // The flagship campaign: a 7-day window.
        let week = 7 * 24 * 60 * 60;
        let annual = annualize(dec("470000"), &window(week)).expect("annualized");
        // 470k per week is ~24.5M per year.
        assert!(
            annual > dec("24000000") && annual < dec("25000000"),
            "{annual}"
        );
    }

    #[test]
    fn annualizing_an_empty_window_is_none() {
        assert_eq!(annualize(dec("100"), &window(0)), None);
    }

    #[test]
    fn effective_cost_reproduces_the_measured_flagship_gap() {
        // $24.0M/yr against $52.2M of equity is ~46% -- an order of magnitude
        // above the 4.75% advertised.
        let spend = Derived::exact(dec("24000000"), Lineage::constant());
        let capital = Derived::exact(dec("52200000"), Lineage::chain_state(1, 100));
        let cost = effective_cost_of_capital(spend, capital, Decimal::ONE).expect("cost");
        assert!(
            *cost.value() > dec("0.45") && *cost.value() < dec("0.47"),
            "{}",
            cost.value()
        );
    }

    #[test]
    fn a_lower_bounded_gross_yields_an_upper_bounded_cost() {
        // R11 -> R13: an eligibility hook makes gross a lower bound, which
        // makes capital a lower bound, which makes the cost an upper one.
        let spend = Derived::exact(dec("100"), Lineage::constant());
        let capital = Derived::bounded(dec("1000"), Lineage::constant(), Bound::Lower);
        let cost = effective_cost_of_capital(spend, capital, Decimal::ONE).expect("cost");
        assert_eq!(cost.bound(), Bound::Upper);
    }

    #[test]
    fn unknown_capital_bound_propagates_to_the_cost() {
        let spend = Derived::exact(dec("100"), Lineage::constant());
        let capital = Derived::bounded(dec("1000"), Lineage::constant(), Bound::Unknown);
        let cost = effective_cost_of_capital(spend, capital, Decimal::ONE).expect("cost");
        assert_eq!(cost.bound(), Bound::Unknown);
    }

    #[test]
    fn non_positive_capital_refuses_rather_than_dividing() {
        let spend = Derived::exact(dec("100"), Lineage::constant());
        let zero = Derived::exact(Decimal::ZERO, Lineage::constant());
        assert!(effective_cost_of_capital(spend, zero, Decimal::ONE).is_none());
    }

    #[test]
    fn spend_reconciliation_accepts_close_and_rejects_far() {
        assert!(spend_reconciles(dec("68000"), dec("66000")));
        assert!(!spend_reconciles(dec("120000"), dec("66000")));
        // Nothing to reconcile against is not a pass.
        assert!(!spend_reconciles(dec("66000"), Decimal::ZERO));
    }

    #[test]
    fn cost_lineage_retains_both_inputs() {
        let spend = Derived::exact(dec("100"), Lineage::constant());
        let capital = Derived::exact(dec("1000"), Lineage::chain_state(1, 7));
        let cost = effective_cost_of_capital(spend, capital, Decimal::ONE).expect("cost");
        assert_eq!(cost.lineage().sources().count(), 2);
    }

    #[test]
    fn partial_coverage_scales_the_spend_to_the_cohort_it_measured() {
        // The live bug: the denominator covered the measured recipients while
        // the numerator covered the whole campaign, inflating the ratio by
        // 1/coverage. At 50% coverage the unscaled answer is twice the truth.
        let spend = Derived::exact(dec("1000"), Lineage::constant());
        let capital = Derived::exact(dec("1000"), Lineage::chain_state(1, 1));
        let cost = effective_cost_of_capital(spend, capital, dec("0.5")).expect("cost");
        assert_eq!(
            *cost.value(),
            dec("0.5"),
            "half the spend bought the measured half of the capital"
        );
    }

    #[test]
    fn full_coverage_is_unchanged_by_the_scaling() {
        let spend = Derived::exact(dec("1000"), Lineage::constant());
        let capital = Derived::exact(dec("1000"), Lineage::chain_state(1, 1));
        let cost = effective_cost_of_capital(spend, capital, Decimal::ONE).expect("cost");
        assert_eq!(*cost.value(), Decimal::ONE);
    }

    #[test]
    fn coverage_below_the_floor_refuses_rather_than_reporting_the_tail() {
        // Measured live: a campaign with 5.1% coverage reported an effective
        // cost 19x its true value, and one with ~0% reported 1.5e18. Scaling
        // makes those coherent but not representative — rewards are too
        // concentrated for a small slice to speak for the program.
        let spend = Derived::exact(dec("1000"), Lineage::constant());
        let capital = Derived::exact(dec("10"), Lineage::chain_state(1, 1));
        assert!(effective_cost_of_capital(spend.clone(), capital.clone(), dec("0.051")).is_none());
        assert!(effective_cost_of_capital(spend.clone(), capital.clone(), Decimal::ZERO).is_none());
        // Just above the floor still reports.
        assert!(effective_cost_of_capital(spend, capital, dec("0.51")).is_some());
    }

    #[test]
    fn a_share_above_one_is_refused_rather_than_deflating_the_cost() {
        // A share greater than 1 would scale the spend *up*; it means the
        // caller's accounting is broken, not that the campaign is expensive.
        let spend = Derived::exact(dec("1000"), Lineage::constant());
        let capital = Derived::exact(dec("1000"), Lineage::chain_state(1, 1));
        assert!(effective_cost_of_capital(spend, capital, dec("1.5")).is_none());
    }

    #[test]
    fn the_euler_shape_no_longer_produces_an_astronomical_rate() {
        // Live run: independent capital rounded to 0 in the display but was a
        // dust value that passed the positivity guard, yielding 1.5e18.
        let spend = Derived::exact(dec("1600000"), Lineage::constant());
        let dust = Derived::exact(dec("0.000000000000000001"), Lineage::chain_state(1, 1));
        assert!(
            effective_cost_of_capital(spend, dust, Decimal::ZERO).is_none(),
            "zero coverage must refuse before the division is even attempted"
        );
    }
}
