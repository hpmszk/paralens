//! Program rollups and the cross-program benchmark.
//!
//! Both are projections computed on read, like [`super::composition`]: pure
//! functions of stored run summaries that pin no new input. Storing them would
//! put a restatement inside the hash of the thing it restates, and would leave
//! every run sealed before this module unable to show them.
//!
//! ## One reading per opportunity
//!
//! Merkl runs an opportunity as a series of weekly campaigns. Their
//! annualized spends are *rates over consecutive windows*, so adding two weeks
//! of one opportunity would double the rate rather than describe it. A rollup
//! therefore reads each opportunity once: its latest **final** run, the most
//! recent window that has closed. Distinct opportunities run concurrently, so
//! their rates do add.
//!
//! Opportunities with no final run are reported as *open*, not averaged in: a
//! provisional window's figures move with every block.
//!
//! ## Bounds survive the sum
//!
//! A sum of values carries the combined bound of its terms ([`Bound::combine`]):
//! same-direction bounds survive, mixed directions become `Unknown`. A ratio of
//! sums carries [`Bound::ratio`]. Nothing here rounds a bound away.
//!
//! ## Scopes are not mixed
//!
//! Independent capital is read either across a whole protocol account or
//! within the campaign's venue ([`AccountScope`]), and the two are not
//! additive. A program whose readings mix scopes withholds its capital-based
//! figures — capital, cost, expansion — and says so, rather than adding them.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::campaign::window::{AnalysisWindow, Finality};
use crate::economics::efficiency::effective_cost_of_capital;
use crate::economics::equity::AccountScope;
use crate::report::artifact::{MetricRow, RunSummary};
use crate::trust::{Bound, Derived, Lineage};

pub const SPEND: &str = "annualized_spend_usd";
pub const CAPITAL: &str = "independent_capital_usd";
pub const COST: &str = "effective_cost_of_capital";

/// Which runs a rollup or benchmark reads.
#[derive(Debug, Clone, Default)]
pub struct Selection<'a> {
    /// The latest final run of each opportunity, newest window first.
    pub readings: Vec<&'a RunSummary>,
    /// The latest run of each opportunity that has no final run yet.
    pub open: Vec<&'a RunSummary>,
}

/// Pick one reading per opportunity from a listing.
///
/// `listing` must be newest-write-first (the API's order), so that among runs
/// of one window the first seen is the latest rerun — the same rule the rest
/// of the store uses, because a run id orders nothing.
#[must_use]
pub fn select_readings<'a>(
    listing: &'a [RunSummary],
    admit: impl Fn(&RunSummary) -> bool,
) -> Selection<'a> {
    let mut finals: BTreeMap<&str, &RunSummary> = BTreeMap::new();
    let mut latest: BTreeMap<&str, &RunSummary> = BTreeMap::new();
    for run in listing.iter().filter(|run| admit(run)) {
        let opportunity = run.campaign.opportunity_id.as_str();
        latest.entry(opportunity).or_insert(run);
        if run.window.finality == Finality::Final {
            finals
                .entry(opportunity)
                .and_modify(|best| {
                    // A later closed window supersedes; a rerun of the same
                    // window does not, since the listing already put the
                    // newest write first.
                    if run.window.end > best.window.end {
                        *best = run;
                    }
                })
                .or_insert(run);
        }
    }

    let mut readings: Vec<&RunSummary> = finals.values().copied().collect();
    readings.sort_by(|left, right| {
        right
            .window
            .end
            .cmp(&left.window.end)
            .then_with(|| left.campaign.name.cmp(&right.campaign.name))
    });
    let mut open: Vec<&RunSummary> = latest
        .into_iter()
        .filter(|(opportunity, _)| !finals.contains_key(opportunity))
        .map(|(_, run)| run)
        .collect();
    open.sort_by(|left, right| left.campaign.name.cmp(&right.campaign.name));
    Selection { readings, open }
}

/// A program's figures, summed over its readings.
///
/// Every figure states how many readings contributed to it, so a total is never
/// read as covering opportunities that withheld the metric.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProgramRollup {
    /// Opportunities with a final reading.
    pub readings: usize,
    /// Opportunities whose windows are all still open.
    pub open: usize,
    /// The span the readings cover: earliest start to latest end.
    pub window: Option<AnalysisWindow>,
    pub annualized_spend_usd: Option<MetricRow>,
    pub spend_readings: usize,
    pub independent_capital_usd: Option<MetricRow>,
    pub capital_readings: usize,
    /// Annualized spend per dollar of independent capital, over the readings
    /// that published a cost of their own. Equal to the capital-weighted mean
    /// of those costs, and to the campaign's own figure for a one-reading
    /// program.
    pub effective_cost_of_capital: Option<MetricRow>,
    pub cost_readings: usize,
    /// Sum of campaign-scoped gross positions over readings with a
    /// composition.
    pub gross_usd: Option<String>,
    /// `gross / equity` over the same readings: how many dollars of position
    /// one dollar of equity presents as.
    pub expansion_multiple: Option<MetricRow>,
    pub composition_readings: usize,
    /// Set when readings measured capital under different [`AccountScope`]s;
    /// every capital-based figure above is then withheld.
    pub capital_scope_mixed: bool,
}

/// Sum a program's readings.
#[must_use]
pub fn program_rollup(selection: &Selection<'_>) -> ProgramRollup {
    let readings = &selection.readings;

    let spend = sum_metric(readings, SPEND);

    let mut scopes: Vec<AccountScope> = readings.iter().map(|run| run.coverage.scope).collect();
    scopes.sort_unstable();
    scopes.dedup();
    let capital_scope_mixed = scopes.len() > 1;
    let capital = if capital_scope_mixed {
        None
    } else {
        sum_metric(readings, CAPITAL)
    };

    // Cost: the spend each reading attributes to its measured cohort, over
    // that cohort's capital — only across readings that cleared the bar for
    // publishing a cost themselves, so the program figure never includes a
    // campaign whose own cost was refused.
    //
    // The cohort's spend is recovered as `cost x capital` from the run's own
    // sealed figures rather than recomputed as `spend x coverage`: coverage is
    // stored rounded, and a one-reading program must reproduce its campaign's
    // cost exactly. Bound and lineage are the spend's, which is what the
    // product restates.
    let priced: Vec<&RunSummary> = readings
        .iter()
        .copied()
        .filter(|run| run.metrics.contains_key(COST))
        .collect();
    let cost = if capital_scope_mixed {
        None
    } else {
        let mut cohort_spend: Option<Derived<Decimal>> = None;
        let mut priced_capital: Option<Derived<Decimal>> = None;
        for run in &priced {
            let (Some(spend), Some(capital), Some(cost)) = (
                run.metrics.get(SPEND),
                derived(run.metrics.get(CAPITAL)),
                run.metrics.get(COST).and_then(MetricRow::decimal),
            ) else {
                continue;
            };
            let spend =
                Derived::bounded(cost * *capital.value(), spend.lineage.clone(), spend.bound);
            cohort_spend = Some(add(cohort_spend, spend));
            priced_capital = Some(add(priced_capital, capital));
        }
        match (cohort_spend, priced_capital) {
            // Spend is already the measured cohort's, so the share is one.
            (Some(spend), Some(capital)) => {
                effective_cost_of_capital(spend, capital, Decimal::ONE).map(MetricRow::from_derived)
            }
            _ => None,
        }
    };

    let mut gross = Decimal::ZERO;
    let mut equity = Decimal::ZERO;
    let mut expansion_bound = Bound::Exact;
    let mut expansion_lineage = Lineage::default();
    let mut composition_readings = 0usize;
    for run in readings {
        let Some(composition) = &run.composition else {
            continue;
        };
        let (Ok(run_gross), Ok(run_equity)) = (
            Decimal::from_str_exact(&composition.gross),
            Decimal::from_str_exact(&composition.equity),
        ) else {
            continue;
        };
        gross += run_gross;
        equity += run_equity;
        // `borrowed_bound` is the composition's bound on its own
        // `gross / equity`; combining it across terms is the bound on the
        // ratio of the sums.
        expansion_bound = expansion_bound.combine(composition.borrowed_bound);
        if let Some(row) = run.metrics.get(CAPITAL) {
            expansion_lineage = Lineage::merged(&expansion_lineage, &row.lineage);
        }
        composition_readings += 1;
    }
    let expansion = (!capital_scope_mixed && composition_readings > 0 && equity > Decimal::ZERO)
        .then(|| gross.checked_div(equity))
        .flatten()
        .map(|value| MetricRow {
            value: value.round_dp(4).normalize().to_string(),
            bound: expansion_bound,
            lineage: expansion_lineage,
        });

    ProgramRollup {
        readings: readings.len(),
        open: selection.open.len(),
        window: span(readings),
        spend_readings: count_metric(readings, SPEND),
        annualized_spend_usd: spend,
        capital_readings: count_metric(readings, CAPITAL),
        independent_capital_usd: capital,
        cost_readings: if cost.is_some() { priced.len() } else { 0 },
        effective_cost_of_capital: cost,
        gross_usd: (composition_readings > 0).then(|| gross.round_dp(2).normalize().to_string()),
        expansion_multiple: expansion,
        composition_readings,
        capital_scope_mixed,
    }
}

/// One opportunity in the cross-program field.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BenchmarkRow {
    /// Whether this opportunity belongs to the program being read.
    pub member: bool,
    /// Identity, withheld for non-members when the reader is a sponsor: a
    /// program's link shows where it stands, not whom it stands beside.
    pub campaign_id: Option<String>,
    pub name: Option<String>,
    pub kind: String,
    pub compute_chain_id: u64,
    pub window: AnalysisWindow,
    pub annualized_spend_usd: Option<MetricRow>,
    pub independent_capital_usd: Option<MetricRow>,
    pub effective_cost_of_capital: Option<MetricRow>,
    pub expansion_multiple: Option<String>,
}

/// The field a program is compared against.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Benchmark {
    /// Final readings across every opportunity in the store, cheapest cost of
    /// capital first; readings without a cost follow, largest spend first.
    pub rows: Vec<BenchmarkRow>,
    /// Rows that publish a cost of capital.
    pub priced: usize,
    /// Where the program's own cost falls among the *other* priced rows:
    /// `rank` 1 is cheapest, out of `of` = those rows plus the program.
    pub program_rank: Option<Rank>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rank {
    pub rank: usize,
    pub of: usize,
}

/// Build the field from every final reading in the store.
///
/// `member` marks the program's own opportunities; `anonymize` withholds the
/// identity of every other row.
#[must_use]
pub fn benchmark(
    listing: &[RunSummary],
    member: impl Fn(&RunSummary) -> bool,
    anonymize: bool,
    program_cost: Option<&MetricRow>,
) -> Benchmark {
    let selection = select_readings(listing, |_| true);
    let mut rows: Vec<(Option<Decimal>, Option<Decimal>, BenchmarkRow)> = selection
        .readings
        .iter()
        .map(|run| {
            let is_member = member(run);
            let hide = anonymize && !is_member;
            let cost = run.metrics.get(COST).and_then(MetricRow::decimal);
            let spend = run.metrics.get(SPEND).and_then(MetricRow::decimal);
            (
                cost,
                spend,
                BenchmarkRow {
                    member: is_member,
                    campaign_id: (!hide).then(|| run.campaign.campaign_id.clone()),
                    name: (!hide).then(|| run.campaign.name.clone()),
                    kind: run.campaign.kind.clone(),
                    compute_chain_id: run.compute_chain_id,
                    window: run.window,
                    annualized_spend_usd: run.metrics.get(SPEND).cloned(),
                    independent_capital_usd: run.metrics.get(CAPITAL).cloned(),
                    effective_cost_of_capital: run.metrics.get(COST).cloned(),
                    expansion_multiple: run
                        .composition
                        .as_ref()
                        .and_then(|composition| composition.expansion_multiple.clone()),
                },
            )
        })
        .collect();

    rows.sort_by(|left, right| match (left.0, right.0) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => right.1.cmp(&left.1),
    });

    let program_rank = program_cost.and_then(MetricRow::decimal).map(|cost| {
        let others: Vec<Decimal> = rows
            .iter()
            .filter(|(_, _, row)| !row.member)
            .filter_map(|(cost, _, _)| *cost)
            .collect();
        Rank {
            rank: 1 + others.iter().filter(|other| **other < cost).count(),
            of: others.len() + 1,
        }
    });

    let priced = rows.iter().filter(|(cost, _, _)| cost.is_some()).count();
    Benchmark {
        rows: rows.into_iter().map(|(_, _, row)| row).collect(),
        priced,
        program_rank,
    }
}

fn derived(row: Option<&MetricRow>) -> Option<Derived<Decimal>> {
    let row = row?;
    Some(Derived::bounded(
        row.decimal()?,
        row.lineage.clone(),
        row.bound,
    ))
}

fn add(acc: Option<Derived<Decimal>>, term: Derived<Decimal>) -> Derived<Decimal> {
    match acc {
        None => term,
        Some(acc) => {
            let (left, left_lineage, left_bound) = acc.parts();
            let (right, right_lineage, right_bound) = term.parts();
            Derived::bounded(
                left + right,
                Lineage::merged(&left_lineage, &right_lineage),
                left_bound.combine(right_bound),
            )
        }
    }
}

fn sum_metric(readings: &[&RunSummary], key: &str) -> Option<MetricRow> {
    readings
        .iter()
        .filter_map(|run| derived(run.metrics.get(key)))
        .fold(None, |acc, term| Some(add(acc, term)))
        .map(MetricRow::from_derived)
}

fn count_metric(readings: &[&RunSummary], key: &str) -> usize {
    readings
        .iter()
        .filter(|run| run.metrics.get(key).and_then(MetricRow::decimal).is_some())
        .count()
}

fn span(readings: &[&RunSummary]) -> Option<AnalysisWindow> {
    let start = readings.iter().map(|run| run.window.start).min()?;
    let end = readings.iter().map(|run| run.window.end).max()?;
    Some(AnalysisWindow {
        start,
        end,
        finality: Finality::Final,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economics::composition::CapitalComposition;
    use crate::report::artifact::{CampaignSummary, Coverage};

    fn dec(text: &str) -> Decimal {
        Decimal::from_str_exact(text).expect("decimal")
    }

    fn metric(value: &str, bound: Bound) -> MetricRow {
        MetricRow {
            value: value.into(),
            bound,
            lineage: Lineage::chain_state(1, 100),
        }
    }

    struct Run {
        opportunity: &'static str,
        campaign: &'static str,
        start: i64,
        end: i64,
        finality: Finality,
        stored_at: i64,
        spend: Option<(&'static str, Bound)>,
        capital: Option<(&'static str, Bound)>,
        cost: bool,
        share: &'static str,
        scope: AccountScope,
        composition: Option<(&'static str, &'static str, Bound)>,
    }

    impl Default for Run {
        fn default() -> Self {
            Self {
                opportunity: "op-a",
                campaign: "0xa1",
                start: 0,
                end: 100,
                finality: Finality::Final,
                stored_at: 1,
                spend: Some(("100", Bound::Exact)),
                capital: Some(("400", Bound::Upper)),
                cost: true,
                share: "1",
                scope: AccountScope::WholeAccount,
                composition: None,
            }
        }
    }

    fn summary(run: Run) -> RunSummary {
        let mut metrics = BTreeMap::new();
        if let Some((value, bound)) = run.spend {
            metrics.insert(SPEND.to_string(), metric(value, bound));
        }
        if let Some((value, bound)) = run.capital {
            metrics.insert(CAPITAL.to_string(), metric(value, bound));
        }
        if run.cost {
            // What the derive step would have sealed: spend scaled to the
            // measured cohort, over that cohort's capital.
            let (spend, capital) = (run.spend.expect("spend"), run.capital.expect("capital"));
            let value = dec(spend.0) * dec(run.share) / dec(capital.0);
            let bound = Bound::ratio(spend.1, capital.1);
            metrics.insert(
                COST.to_string(),
                metric(&value.normalize().to_string(), bound),
            );
        }
        RunSummary {
            run_id: format!("blake3:{}{}", run.campaign, run.stored_at),
            output_hash: "blake3:h".into(),
            campaign: CampaignSummary {
                campaign_id: run.campaign.into(),
                opportunity_id: run.opportunity.into(),
                kind: "AAVE_SUPPLY".into(),
                name: run.campaign.into(),
                advertised_apr: None,
                native_apr: None,
                reward_token: None,
                finality: run.finality,
                eligibility_gated: false,
                forwarding_enabled: false,
            },
            compute_chain_id: 1,
            distribution_chain_id: 1,
            window: AnalysisWindow {
                start: run.start,
                end: run.end,
                finality: run.finality,
            },
            metric_version: 2,
            adapter_version: 1,
            metrics,
            coverage: Coverage {
                recipients_total: 10,
                recipients_measured: 10,
                reward_share_measured: run.share.into(),
                scope: run.scope,
            },
            concentration: None,
            risk: None,
            stored_at: Some(run.stored_at),
            recipient_count: 10,
            composition: run
                .composition
                .map(|(gross, equity, bound)| CapitalComposition {
                    recipients: 10,
                    gross: gross.into(),
                    equity: equity.into(),
                    borrowed: "0".into(),
                    borrowed_share: "0".into(),
                    expansion_multiple: None,
                    equity_at_risk: None,
                    equity_at_risk_share: None,
                    cost_per_position: None,
                    cost_per_position_bound: Bound::Unknown,
                    equity_bound: Bound::Upper,
                    borrowed_bound: bound,
                    gross_bound: Bound::Exact,
                }),
            refusal_reasons: Vec::new(),
            refusal_count: 0,
            trusts_merkl: false,
        }
    }

    /// Newest write first, as the API hands listings over.
    fn listing(mut runs: Vec<RunSummary>) -> Vec<RunSummary> {
        runs.sort_by_key(|run| std::cmp::Reverse(run.stored_at));
        runs
    }

    #[test]
    fn weekly_campaigns_of_one_opportunity_are_read_once_not_summed() {
        let runs = listing(vec![
            summary(Run {
                campaign: "0xweek1",
                start: 0,
                end: 100,
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                campaign: "0xweek2",
                start: 100,
                end: 200,
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let selection = select_readings(&runs, |_| true);
        assert_eq!(selection.readings.len(), 1);
        assert_eq!(selection.readings[0].campaign.campaign_id, "0xweek2");
        let rollup = program_rollup(&selection);
        assert_eq!(rollup.annualized_spend_usd.expect("spend").value, "100");
    }

    #[test]
    fn a_provisional_window_is_open_not_read() {
        let runs = listing(vec![
            summary(Run {
                campaign: "0xclosed",
                end: 100,
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                campaign: "0xrunning",
                start: 100,
                end: 150,
                finality: Finality::Provisional,
                stored_at: 2,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xonlyopen",
                finality: Finality::Provisional,
                stored_at: 3,
                ..Run::default()
            }),
        ]);
        let selection = select_readings(&runs, |_| true);
        assert_eq!(selection.readings.len(), 1);
        assert_eq!(selection.readings[0].campaign.campaign_id, "0xclosed");
        assert_eq!(selection.open.len(), 1);
        assert_eq!(selection.open[0].campaign.campaign_id, "0xonlyopen");
    }

    #[test]
    fn a_rerun_of_the_same_window_takes_the_newest_write() {
        let runs = listing(vec![
            summary(Run {
                spend: Some(("1", Bound::Exact)),
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                spend: Some(("2", Bound::Exact)),
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        assert_eq!(rollup.annualized_spend_usd.expect("spend").value, "2");
    }

    #[test]
    fn distinct_opportunities_sum_and_same_direction_bounds_survive() {
        let runs = listing(vec![
            summary(Run {
                opportunity: "op-a",
                campaign: "0xa",
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xb",
                spend: Some(("50", Bound::Exact)),
                capital: Some(("100", Bound::Upper)),
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        let spend = rollup.annualized_spend_usd.expect("spend");
        assert_eq!((spend.value.as_str(), spend.bound), ("150", Bound::Exact));
        let capital = rollup.independent_capital_usd.expect("capital");
        assert_eq!(
            (capital.value.as_str(), capital.bound),
            ("500", Bound::Upper)
        );
        // Exact spend over an upper-bounded capital is a lower-bounded cost.
        let cost = rollup.effective_cost_of_capital.expect("cost");
        assert_eq!((cost.value.as_str(), cost.bound), ("0.3", Bound::Lower));
        assert_eq!(rollup.cost_readings, 2);
    }

    #[test]
    fn mixed_direction_bounds_become_unknown_rather_than_picking_one() {
        let runs = listing(vec![
            summary(Run {
                opportunity: "op-a",
                campaign: "0xa",
                capital: Some(("100", Bound::Upper)),
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xb",
                capital: Some(("100", Bound::Lower)),
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        assert_eq!(
            rollup.independent_capital_usd.expect("capital").bound,
            Bound::Unknown
        );
        assert_eq!(
            rollup.effective_cost_of_capital.expect("cost").bound,
            Bound::Unknown
        );
    }

    #[test]
    fn a_reading_that_withheld_a_metric_is_counted_not_silently_dropped() {
        let runs = listing(vec![
            summary(Run {
                opportunity: "op-a",
                campaign: "0xa",
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xb",
                spend: None,
                cost: false,
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        assert_eq!(rollup.readings, 2);
        assert_eq!(rollup.spend_readings, 1);
        assert_eq!(rollup.cost_readings, 1);
        assert_eq!(rollup.capital_readings, 2);
    }

    #[test]
    fn cost_excludes_readings_whose_own_cost_was_refused() {
        // op-b's capital is real, but its run refused a cost (coverage below
        // the floor); letting it into the denominator would cheapen the
        // program with capital nobody priced.
        let runs = listing(vec![
            summary(Run {
                opportunity: "op-a",
                campaign: "0xa",
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xb",
                capital: Some(("1000000", Bound::Upper)),
                cost: false,
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        assert_eq!(
            rollup.effective_cost_of_capital.expect("cost").value,
            "0.25"
        );
    }

    #[test]
    fn one_reading_reproduces_the_campaigns_own_cost() {
        // Measured: Aave USDe looping, Sep 11-18 — spend 24,890,934.89838,
        // capital 63,244,588.44046 and a sealed cost of 0.392472759331,
        // computed from an unrounded coverage that the stored 0.997222 would
        // miss in the seventh digit.
        let mut run = summary(Run {
            spend: Some(("24890934.89838", Bound::Exact)),
            capital: Some(("63244588.44046", Bound::Unknown)),
            share: "0.997222",
            ..Run::default()
        });
        run.metrics
            .insert(COST.into(), metric("0.392472759331", Bound::Unknown));
        let runs = listing(vec![run]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        let cost = rollup.effective_cost_of_capital.expect("cost");
        assert_eq!(dec(&cost.value), dec("0.392472759331"));
        assert_eq!(cost.bound, Bound::Unknown);
    }

    #[test]
    fn coverage_scales_spend_before_it_meets_capital() {
        let runs = listing(vec![summary(Run {
            share: "0.5",
            ..Run::default()
        })]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        assert_eq!(
            rollup.effective_cost_of_capital.expect("cost").value,
            "0.125"
        );
    }

    #[test]
    fn expansion_is_the_ratio_of_summed_gross_to_summed_equity() {
        let runs = listing(vec![
            summary(Run {
                opportunity: "op-a",
                campaign: "0xa",
                composition: Some(("900", "100", Bound::Lower)),
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xb",
                composition: Some(("100", "100", Bound::Lower)),
                stored_at: 2,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-c",
                campaign: "0xc",
                stored_at: 3,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        let expansion = rollup.expansion_multiple.expect("expansion");
        assert_eq!(
            (expansion.value.as_str(), expansion.bound),
            ("5", Bound::Lower)
        );
        assert_eq!(rollup.composition_readings, 2);
        assert_eq!(rollup.gross_usd.as_deref(), Some("1000"));
    }

    #[test]
    fn capital_measured_under_different_scopes_is_withheld_not_added() {
        let runs = listing(vec![
            summary(Run {
                opportunity: "op-a",
                campaign: "0xa",
                composition: Some(("900", "100", Bound::Lower)),
                stored_at: 1,
                ..Run::default()
            }),
            summary(Run {
                opportunity: "op-b",
                campaign: "0xb",
                scope: AccountScope::CampaignVenue,
                composition: Some(("100", "100", Bound::Lower)),
                stored_at: 2,
                ..Run::default()
            }),
        ]);
        let rollup = program_rollup(&select_readings(&runs, |_| true));
        assert!(rollup.capital_scope_mixed);
        assert!(rollup.independent_capital_usd.is_none());
        assert!(rollup.effective_cost_of_capital.is_none());
        assert!(rollup.expansion_multiple.is_none());
        // Spend does not depend on how capital was scoped.
        assert_eq!(rollup.annualized_spend_usd.expect("spend").value, "200");
    }

    #[test]
    fn an_empty_program_has_no_figures_rather_than_zeros() {
        let rollup = program_rollup(&Selection::default());
        assert_eq!(rollup.readings, 0);
        assert!(rollup.annualized_spend_usd.is_none());
        assert!(rollup.effective_cost_of_capital.is_none());
        assert!(rollup.expansion_multiple.is_none());
        assert!(rollup.window.is_none());
    }

    #[test]
    fn the_benchmark_hides_other_programs_and_ranks_among_them() {
        let mut cheap = Run {
            opportunity: "op-cheap",
            campaign: "0xcheap",
            stored_at: 1,
            ..Run::default()
        };
        cheap.capital = Some(("1000", Bound::Upper));
        let mut dear = Run {
            opportunity: "op-dear",
            campaign: "0xdear",
            stored_at: 2,
            ..Run::default()
        };
        dear.capital = Some(("10", Bound::Upper));
        let mut unpriced = Run {
            opportunity: "op-x",
            campaign: "0xx",
            stored_at: 3,
            ..Run::default()
        };
        unpriced.cost = false;
        let mine = Run {
            opportunity: "op-mine",
            campaign: "0xmine",
            stored_at: 4,
            ..Run::default()
        };

        let runs = listing(vec![
            summary(cheap),
            summary(dear),
            summary(unpriced),
            summary(mine),
        ]);
        let is_mine = |run: &RunSummary| run.campaign.opportunity_id == "op-mine";
        let program = program_rollup(&select_readings(&runs, is_mine));
        let field = benchmark(
            &runs,
            is_mine,
            true,
            program.effective_cost_of_capital.as_ref(),
        );

        assert_eq!(field.rows.len(), 4);
        assert_eq!(field.priced, 3);
        assert_eq!(
            field.rows.last().expect("row").campaign_id,
            None,
            "unpriced sorts last"
        );
        for row in &field.rows {
            assert_eq!(
                row.campaign_id.is_some(),
                row.member,
                "only members are named"
            );
            assert_eq!(row.name.is_some(), row.member);
        }
        // Program cost 0.25 sits between cheap (0.1) and dear (10).
        assert_eq!(field.program_rank, Some(Rank { rank: 2, of: 3 }));

        let named = benchmark(&runs, is_mine, false, None);
        assert!(named.rows.iter().all(|row| row.campaign_id.is_some()));
        assert_eq!(named.program_rank, None);
    }
}
