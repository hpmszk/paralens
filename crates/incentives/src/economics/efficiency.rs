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

/// Effective cost of capital: annualized spend per dollar of independent
/// capital, expressed as a rate (0.46 == 46% APR).
///
/// Takes an **already time-weighted** independent capital figure and does not
/// average it again — the window weighting happens once, upstream.
///
/// Returns `None` when capital is not positive, which is a refusal rather than
/// an infinity.
#[must_use]
pub fn effective_cost_of_capital(
    annualized_spend: Derived<Decimal>,
    independent_capital: Derived<Decimal>,
) -> Option<Derived<Decimal>> {
    if *independent_capital.value() <= Decimal::ZERO {
        return None;
    }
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
        let cost = effective_cost_of_capital(spend, capital).expect("cost");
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
        let cost = effective_cost_of_capital(spend, capital).expect("cost");
        assert_eq!(cost.bound(), Bound::Upper);
    }

    #[test]
    fn unknown_capital_bound_propagates_to_the_cost() {
        let spend = Derived::exact(dec("100"), Lineage::constant());
        let capital = Derived::bounded(dec("1000"), Lineage::constant(), Bound::Unknown);
        let cost = effective_cost_of_capital(spend, capital).expect("cost");
        assert_eq!(cost.bound(), Bound::Unknown);
    }

    #[test]
    fn non_positive_capital_refuses_rather_than_dividing() {
        let spend = Derived::exact(dec("100"), Lineage::constant());
        let zero = Derived::exact(Decimal::ZERO, Lineage::constant());
        assert!(effective_cost_of_capital(spend, zero).is_none());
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
        let cost = effective_cost_of_capital(spend, capital).expect("cost");
        assert_eq!(cost.lineage().sources().count(), 2);
    }
}
