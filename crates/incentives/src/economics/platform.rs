//! The distributor's view: what a book of campaigns shows about the engine
//! that paid them and the outcomes it paid for.
//!
//! A sponsor's program asks *what did my spend buy?*. The platform the
//! campaigns run on (Merkl) asks four other questions, and this projection is
//! the one place that answers them from sealed artifacts:
//!
//! 1. **Was each distribution computed as its rules say?** — from verify runs,
//!    which rebuild shares from the event log and never take the claim as an
//!    input.
//! 2. **What did the book's headline TVL consist of?** — gross position against
//!    the equity underneath it, and what that makes a dollar of each cost.
//! 3. **What stayed?** — cohort runs, with the caveat that matters most to a
//!    distributor whose opportunities re-up weekly: a post window paid by the
//!    next campaign is not "after incentives stopped".
//! 4. **What would a sponsor trip over?** — the refusals that are properties of
//!    a campaign's configuration rather than of this engine.
//!
//! ## A projection, not a measurement
//!
//! Like [`crate::economics::rollup`], everything here is a pure function of
//! artifacts already sealed. It pins no input and is computed on read, so it
//! can never disagree with the runs it summarizes.
//!
//! ## Nothing here names a sponsor
//!
//! The reader is the distributor, not any one sponsor. Opportunities are
//! labelled by campaign type and chain only; campaign ids, opportunity ids and
//! names never enter this type, so no route can leak them through it. The
//! shape itself is the guarantee, not a render-time switch.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::economics::efficiency::SECONDS_PER_YEAR;
use crate::economics::rollup::{program_rollup, ProgramRollup, Selection, SPEND};
use crate::refusal::RefusalReason;
use crate::report::artifact::{CampaignReport, MetricRow, RunSummary};
use crate::run::cohort::IncentivizedWindow;
use crate::store::{StoredCohort, StoredVerify};
use crate::trust::Bound;
use crate::verify::divergence::DivergenceClass;

/// Merkl's published fee schedule, used only to state what a book is worth to
/// the distributor. Source: <https://docs.merkl.xyz/distribute-with-merkl/fee-model>
/// (read 2026-09-30): 3% of distributed incentives, degressive to 1.5% above
/// $5M per sponsor, less 25% for a commitment above $500k.
pub const FEE_SOURCE: &str = "https://docs.merkl.xyz/distribute-with-merkl/fee-model";
pub const FEE_BASE_RATE: &str = "0.03";
pub const FEE_FLOOR_RATE: &str = "0.015";
pub const FEE_COMMITMENT_DISCOUNT: &str = "0.25";
pub const FEE_COMMITMENT_THRESHOLD_USD: &str = "500000";

/// A recipient counts as paid by an opportunity when it holds at least this
/// share of that opportunity's rewards. Below it, "the same address" is dust
/// that happened to touch two pools, not a desk working both.
pub const SHARED_MIN_SHARE: &str = "0.01";

/// A cohort member whose campaign-period position is within this fraction of
/// its baseline is treated as having held steady.
pub const STEADY_BAND: &str = "0.05";

/// The indicative price of the outcome and verification layer, as a share of
/// the fee it protects. A proposal, stated as one so a reader can see what it
/// is anchored to: a fraction of the distributor's own take on the campaigns
/// measured, so it scales with the book and never exceeds what the book earns.
pub const INDICATIVE_SHARE_OF_FEE: &str = "0.05";

/// Refusals that describe a campaign's configuration, as opposed to a limit of
/// this engine (unsupported venue, unreadable position, open window). These are
/// the ones a distributor can act on before launch.
pub const CONFIG_REASONS: &[RefusalReason] = &[
    RefusalReason::SpendUnreconciled,
    RefusalReason::TvlScopeMismatch,
    RefusalReason::NonMonotonicScoring,
    RefusalReason::EligibilityListPresent,
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlatformView {
    /// Opportunities admitted to this view, with or without a final window.
    pub opportunities_total: usize,
    /// One reading per opportunity, summed with the same rules as a program.
    pub book: ProgramRollup,
    /// Coverage-scaled spend over gross position, across the readings that
    /// published a cost per position: `Σ cpp·gross / Σ gross`.
    pub book_cost_per_position: Option<String>,
    pub book_cost_per_position_bound: Bound,
    pub book_cost_per_position_readings: usize,
    /// [`Self::shared_annual_usd`] over the book's annualized spend.
    pub shared_share_of_book: Option<String>,
    pub fees: FeeModel,
    pub rows: Vec<OpportunityRow>,
    pub concentration: ConcentrationSummary,
    pub shared_recipients: Vec<SharedRecipient>,
    /// Annualized reward paid to [`Self::shared_recipients`], summed.
    pub shared_annual_usd: Option<String>,
    pub shared_min_share: String,
    pub steady_band: String,
    pub config: Vec<ConfigFinding>,
    pub verification: Vec<VerificationRow>,
    pub verification_totals: VerificationTotals,
    pub retention_totals: RetentionTotals,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VerificationTotals {
    pub runs: usize,
    pub recipients_claimed: usize,
    pub recipients_measured: usize,
    pub agreed: usize,
    pub explained: usize,
    pub findings: usize,
    pub slowest_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RetentionTotals {
    /// Readings with a final cohort run.
    pub measured: usize,
    /// Of those, how many had the next campaign paying in the post window.
    pub post_incentivized: usize,
}

/// What the book is worth to the distributor under its own fee schedule.
///
/// A range, not a point: the schedule is degressive per sponsor and discounted
/// on commitment, and nothing in a run says which tier a sponsor sits in. The
/// low end is the floor rate less the commitment discount; the high end is the
/// base rate.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FeeModel {
    pub source: String,
    pub base_rate: String,
    pub floor_rate: String,
    pub commitment_discount: String,
    pub commitment_threshold_usd: String,
    /// Annualized fee on the book's spend at the lowest effective rate.
    pub annual_fee_low_usd: Option<String>,
    /// Annualized fee on the book's spend at the base rate.
    pub annual_fee_high_usd: Option<String>,
    /// The fee on every $10M of sponsor budget, low and high: what one renewal
    /// or one committed program is worth to the distributor.
    pub fee_per_10m_low_usd: String,
    pub fee_per_10m_high_usd: String,
    /// [`INDICATIVE_SHARE_OF_FEE`], and what it comes to on this book.
    pub indicative_share: String,
    pub indicative_annual_low_usd: Option<String>,
    pub indicative_annual_high_usd: Option<String>,
}

/// One opportunity's latest final reading, without anything that identifies
/// the sponsor.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OpportunityRow {
    /// Merkl campaign type, e.g. `AAVE_SUPPLY`.
    pub kind: String,
    pub compute_chain_id: u64,
    pub window_start: i64,
    pub window_end: i64,
    pub annualized_spend_usd: Option<MetricRow>,
    /// The headline position: what TVL-style dashboards report.
    pub gross_usd: Option<String>,
    pub gross_bound: Option<Bound>,
    pub equity_usd: Option<MetricRow>,
    pub expansion_multiple: Option<String>,
    pub expansion_bound: Option<Bound>,
    pub cost_per_equity: Option<MetricRow>,
    pub cost_per_position: Option<String>,
    pub cost_per_position_bound: Option<Bound>,
    /// Merkl's advertised APR, in percent, as published.
    pub advertised_apr: Option<String>,
    pub recipients: usize,
    pub recipients_to_half: Option<usize>,
    pub top_n: Option<usize>,
    pub top_n_share: Option<String>,
    pub coverage_share: String,
    pub config_reasons: Vec<RefusalReason>,
    pub retention: Option<RetentionReading>,
}

/// A final cohort run's result, reduced to what a distributor reads.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RetentionReading {
    pub recipients_measured: usize,
    /// Share of all rewards the measured cohort holds.
    pub reward_share_measured: Option<String>,
    /// Reward-weighted share of campaign-period position still held after.
    pub weighted_retention: Option<String>,
    /// The whole rewarded cohort's position during the campaign over its
    /// position before, summed in the position's own units (they cancel).
    /// Entrants count, holding nothing in the baseline: whether a campaign
    /// added position is exactly the question they answer.
    pub during_vs_baseline: Option<String>,
    /// The same cohort's position after, over before.
    pub post_vs_baseline: Option<String>,
    /// Recipients that held nothing before the campaign.
    pub absent_in_baseline: usize,
    /// Share of the cohort's rewards paid to members already present before,
    /// whose position moved by less than [`STEADY_BAND`] — paid for holding
    /// still.
    pub steady_reward_share: Option<String>,
    pub bound: Bound,
    pub baseline_incentivized: bool,
    pub post_incentivized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConcentrationSummary {
    pub readings: usize,
    /// Readings where three addresses or fewer take half of the rewards.
    pub half_by_three_or_fewer: usize,
}

/// An address paid materially by more than one opportunity.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SharedRecipient {
    pub address: String,
    /// Indices into [`PlatformView::rows`], with the share held in each.
    pub holdings: Vec<(usize, String)>,
    pub chains: Vec<u64>,
    /// Σ share × annualized spend over the holdings.
    pub annual_usd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConfigFinding {
    pub reason: RefusalReason,
    pub readings: usize,
    pub of: usize,
    /// The engine's own account of each instance, without its subject.
    pub details: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VerificationRow {
    /// Index into [`PlatformView::rows`] when the campaign has a reading here.
    pub row: Option<usize>,
    pub kind: Option<String>,
    pub chain_id: u64,
    pub window_start: i64,
    pub window_end: i64,
    pub merkl_root: String,
    pub accrual_cutoff: i64,
    pub tolerance: String,
    pub recipients_claimed: usize,
    pub recipients_measured: usize,
    pub findings: usize,
    /// Recipients whose claim agreed with the reconstruction.
    pub agreed: usize,
    /// Recipients whose divergence a named, non-finding class explains.
    pub explained: usize,
    pub wall_seconds: Option<u64>,
    /// Count of recipients per divergence class.
    pub classes: BTreeMap<DivergenceClass, usize>,
    pub unexplained: Vec<UnexplainedDivergence>,
    pub output_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UnexplainedDivergence {
    pub address: String,
    pub claimed_share: String,
    pub derived_share: Option<String>,
    /// `(claimed - derived) / derived`: positive means paid more than the
    /// reconstruction supports.
    pub relative: Option<String>,
    /// The divergence in USD over the verified window, when the campaign has a
    /// reading to price it. Bound `Unknown`: shares are renormalized over the
    /// verified set, which is rescaled by that set's share of all rewards.
    pub window_usd: Option<String>,
}

fn dec(raw: &str) -> Option<Decimal> {
    Decimal::from_str_exact(raw.trim()).ok()
}

fn money(value: Decimal) -> String {
    value.round_dp(2).normalize().to_string()
}

fn ratio(value: Decimal) -> String {
    value.round_dp(6).normalize().to_string()
}

/// Build the platform view over what a scope admits.
///
/// `listing` is newest-write-first and already scope-filtered; `reports` holds
/// the full artifact of each reading in `selection` (others are ignored);
/// `cohorts` and `verifies` are scope-filtered and newest-write-first.
#[must_use]
pub fn platform_view(
    listing: &[RunSummary],
    selection: &Selection<'_>,
    reports: &[CampaignReport],
    cohorts: &[StoredCohort],
    verifies: &[StoredVerify],
) -> PlatformView {
    let book = program_rollup(selection);
    let fees = fee_model(book.annualized_spend_usd.as_ref());

    let by_run: BTreeMap<&str, &CampaignReport> = reports
        .iter()
        .map(|report| (report.run_id.as_str(), report))
        .collect();

    let rows: Vec<OpportunityRow> = selection
        .readings
        .iter()
        .map(|run| opportunity_row(run, listing, cohorts))
        .collect();

    let concentration = ConcentrationSummary {
        readings: selection
            .readings
            .iter()
            .filter(|run| run.concentration.is_some())
            .count(),
        half_by_three_or_fewer: selection
            .readings
            .iter()
            .filter_map(|run| run.concentration.as_ref())
            .filter(|c| c.recipients_to_half <= 3)
            .count(),
    };

    let shared_recipients = shared_recipients(selection, &by_run);
    let shared_annual_usd = (!shared_recipients.is_empty()).then(|| {
        money(
            shared_recipients
                .iter()
                .filter_map(|shared| dec(&shared.annual_usd))
                .sum(),
        )
    });

    let config = config_findings(selection, &by_run);
    let verification = verification_rows(listing, selection, &by_run, verifies);
    let verification_totals = VerificationTotals {
        runs: verification.len(),
        recipients_claimed: verification.iter().map(|v| v.recipients_claimed).sum(),
        recipients_measured: verification.iter().map(|v| v.recipients_measured).sum(),
        agreed: verification.iter().map(|v| v.agreed).sum(),
        explained: verification.iter().map(|v| v.explained).sum(),
        findings: verification.iter().map(|v| v.findings).sum(),
        slowest_seconds: verification.iter().filter_map(|v| v.wall_seconds).max(),
    };
    let retention_totals = RetentionTotals {
        measured: rows.iter().filter(|row| row.retention.is_some()).count(),
        post_incentivized: rows
            .iter()
            .filter_map(|row| row.retention.as_ref())
            .filter(|retention| retention.post_incentivized)
            .count(),
    };

    let (book_cost_per_position, book_cost_per_position_bound, book_cost_per_position_readings) =
        book_cost_per_position(&rows);
    let shared_share_of_book = shared_annual_usd
        .as_deref()
        .and_then(dec)
        .zip(
            book.annualized_spend_usd
                .as_ref()
                .and_then(MetricRow::decimal),
        )
        .filter(|(_, spend)| *spend > Decimal::ZERO)
        .map(|(shared, spend)| ratio(shared / spend));

    let opportunities_total = {
        let mut ids: Vec<&str> = listing
            .iter()
            .map(|run| run.campaign.opportunity_id.as_str())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    };

    PlatformView {
        opportunities_total,
        book,
        book_cost_per_position,
        book_cost_per_position_bound,
        book_cost_per_position_readings,
        shared_share_of_book,
        fees,
        rows,
        concentration,
        shared_recipients,
        shared_annual_usd,
        shared_min_share: SHARED_MIN_SHARE.to_string(),
        steady_band: STEADY_BAND.to_string(),
        config,
        verification_totals,
        retention_totals,
        verification,
    }
}

fn book_cost_per_position(rows: &[OpportunityRow]) -> (Option<String>, Bound, usize) {
    let mut weighted = Decimal::ZERO;
    let mut gross_total = Decimal::ZERO;
    let mut bound = Bound::Exact;
    let mut readings = 0;
    for row in rows {
        let (Some(rate), Some(gross)) = (
            row.cost_per_position.as_deref().and_then(dec),
            row.gross_usd.as_deref().and_then(dec),
        ) else {
            continue;
        };
        weighted += rate * gross;
        gross_total += gross;
        bound = bound.combine(row.cost_per_position_bound.unwrap_or(Bound::Unknown));
        readings += 1;
    }
    if gross_total <= Decimal::ZERO {
        return (None, Bound::Unknown, 0);
    }
    (Some(ratio(weighted / gross_total)), bound, readings)
}

fn fee_model(spend: Option<&MetricRow>) -> FeeModel {
    let base = dec(FEE_BASE_RATE).unwrap_or_default();
    let floor = dec(FEE_FLOOR_RATE).unwrap_or_default();
    let discount = dec(FEE_COMMITMENT_DISCOUNT).unwrap_or_default();
    let share = dec(INDICATIVE_SHARE_OF_FEE).unwrap_or_default();
    let spend = spend.and_then(MetricRow::decimal);
    FeeModel {
        source: FEE_SOURCE.to_string(),
        base_rate: FEE_BASE_RATE.to_string(),
        floor_rate: FEE_FLOOR_RATE.to_string(),
        commitment_discount: FEE_COMMITMENT_DISCOUNT.to_string(),
        commitment_threshold_usd: FEE_COMMITMENT_THRESHOLD_USD.to_string(),
        annual_fee_low_usd: spend.map(|s| money(s * floor * (Decimal::ONE - discount))),
        annual_fee_high_usd: spend.map(|s| money(s * base)),
        fee_per_10m_low_usd: money(Decimal::from(10_000_000) * floor * (Decimal::ONE - discount)),
        fee_per_10m_high_usd: money(Decimal::from(10_000_000) * base),
        indicative_share: INDICATIVE_SHARE_OF_FEE.to_string(),
        indicative_annual_low_usd: spend
            .map(|s| money(s * floor * (Decimal::ONE - discount) * share)),
        indicative_annual_high_usd: spend.map(|s| money(s * base * share)),
    }
}

fn opportunity_row(
    run: &RunSummary,
    listing: &[RunSummary],
    cohorts: &[StoredCohort],
) -> OpportunityRow {
    let composition = run.composition.as_ref();
    let config_reasons: Vec<RefusalReason> = run
        .refusal_reasons
        .iter()
        .copied()
        .filter(|reason| CONFIG_REASONS.contains(reason))
        .collect();
    OpportunityRow {
        kind: run.campaign.kind.clone(),
        compute_chain_id: run.compute_chain_id,
        window_start: run.window.start,
        window_end: run.window.end,
        annualized_spend_usd: run.metrics.get(SPEND).cloned(),
        gross_usd: composition.map(|c| c.gross.clone()),
        gross_bound: composition.map(|c| c.gross_bound),
        equity_usd: run.metrics.get(crate::economics::rollup::CAPITAL).cloned(),
        expansion_multiple: composition.and_then(|c| c.expansion_multiple.clone()),
        expansion_bound: composition.map(|c| c.borrowed_bound),
        cost_per_equity: run.metrics.get(crate::economics::rollup::COST).cloned(),
        cost_per_position: composition.and_then(|c| c.cost_per_position.clone()),
        cost_per_position_bound: composition
            .filter(|c| c.cost_per_position.is_some())
            .map(|c| c.cost_per_position_bound),
        advertised_apr: run.campaign.advertised_apr.clone(),
        recipients: run.recipient_count,
        recipients_to_half: run.concentration.as_ref().map(|c| c.recipients_to_half),
        top_n: run.concentration.as_ref().map(|c| c.top_n),
        top_n_share: run.concentration.as_ref().map(|c| c.top_n_share.clone()),
        coverage_share: run.coverage.reward_share_measured.clone(),
        config_reasons,
        retention: retention_reading(run, listing, cohorts),
    }
}

/// Whether another campaign on the same opportunity was paying during
/// `[start, end)`, judged from the runs in the listing.
///
/// This can confirm "yes" but not "no": a sibling campaign nobody has run is
/// not in the listing. It exists because cohort runs sealed before the
/// concurrency check carry an empty list that means "not checked", and an
/// artifact cannot say which of the two its emptiness is.
fn sibling_paying(run: &RunSummary, listing: &[RunSummary], start: i64, end: i64) -> bool {
    listing.iter().any(|other| {
        other.campaign.opportunity_id == run.campaign.opportunity_id
            && !other
                .campaign
                .campaign_id
                .eq_ignore_ascii_case(&run.campaign.campaign_id)
            && other.window.start < end
            && other.window.end > start
    })
}

/// The newest final cohort run for a campaign that measured anyone.
fn retention_reading(
    run: &RunSummary,
    listing: &[RunSummary],
    cohorts: &[StoredCohort],
) -> Option<RetentionReading> {
    let campaign_id = run.campaign.campaign_id.as_str();
    let cohort = cohorts.iter().map(|stored| &stored.report).find(|report| {
        report.campaign_id.eq_ignore_ascii_case(campaign_id)
            && report.retention_is_final
            && report.established_anything()
    })?;

    let steady = dec(STEADY_BAND).unwrap_or_default();
    let (mut baseline, mut during, mut post) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    let (mut steady_weight, mut weight) = (Decimal::ZERO, Decimal::ZERO);
    for member in &cohort.recipients {
        let share = dec(&member.reward_share).unwrap_or_default();
        weight += share;
        let (Some(b), Some(d), Some(p)) = (
            dec(&member.balance.baseline),
            dec(&member.balance.during),
            dec(&member.balance.post),
        ) else {
            continue;
        };
        baseline += b;
        during += d;
        post += p;
        if b > Decimal::ZERO && ((d - b) / b).abs() < steady {
            steady_weight += share;
        }
    }

    Some(RetentionReading {
        recipients_measured: cohort.recipients_measured,
        reward_share_measured: cohort.reward_share_measured.clone(),
        weighted_retention: cohort.weighted_retention.clone(),
        during_vs_baseline: (baseline > Decimal::ZERO).then(|| ratio(during / baseline)),
        post_vs_baseline: (baseline > Decimal::ZERO).then(|| ratio(post / baseline)),
        absent_in_baseline: cohort.absent_in_baseline,
        steady_reward_share: (weight > Decimal::ZERO).then(|| ratio(steady_weight / weight)),
        bound: cohort.weighted_retention_bound,
        baseline_incentivized: cohort
            .concurrent_incentives
            .iter()
            .any(|c| c.window == IncentivizedWindow::Baseline)
            || sibling_paying(
                run,
                listing,
                cohort.windows.baseline.start,
                cohort.windows.baseline.end,
            ),
        post_incentivized: cohort
            .concurrent_incentives
            .iter()
            .any(|c| c.window == IncentivizedWindow::Post)
            || sibling_paying(
                run,
                listing,
                cohort.windows.post.start,
                cohort.windows.post.end,
            ),
    })
}

fn shared_recipients(
    selection: &Selection<'_>,
    by_run: &BTreeMap<&str, &CampaignReport>,
) -> Vec<SharedRecipient> {
    let floor = dec(SHARED_MIN_SHARE).unwrap_or_default();
    // address -> [(row, share, chain, annual usd)]
    let mut holdings: BTreeMap<String, Vec<(usize, Decimal, u64, Decimal)>> = BTreeMap::new();
    for (index, run) in selection.readings.iter().enumerate() {
        let Some(report) = by_run.get(run.run_id.as_str()) else {
            continue;
        };
        let spend = run
            .metrics
            .get(SPEND)
            .and_then(MetricRow::decimal)
            .unwrap_or_default();
        for recipient in &report.recipients {
            let Some(share) = dec(&recipient.reward_share) else {
                continue;
            };
            if share < floor {
                continue;
            }
            holdings
                .entry(recipient.address.to_ascii_lowercase())
                .or_default()
                .push((index, share, run.compute_chain_id, share * spend));
        }
    }

    let mut shared: Vec<SharedRecipient> = holdings
        .into_iter()
        .filter(|(_, held)| held.len() > 1)
        .map(|(address, held)| {
            let mut chains: Vec<u64> = held.iter().map(|(_, _, chain, _)| *chain).collect();
            chains.sort_unstable();
            chains.dedup();
            SharedRecipient {
                address,
                annual_usd: money(held.iter().map(|(_, _, _, usd)| *usd).sum()),
                holdings: held
                    .iter()
                    .map(|(index, share, _, _)| (*index, ratio(*share)))
                    .collect(),
                chains,
            }
        })
        .collect();
    shared.sort_by(|a, b| {
        dec(&b.annual_usd)
            .unwrap_or_default()
            .cmp(&dec(&a.annual_usd).unwrap_or_default())
    });
    shared
}

fn config_findings(
    selection: &Selection<'_>,
    by_run: &BTreeMap<&str, &CampaignReport>,
) -> Vec<ConfigFinding> {
    let of = selection.readings.len();
    CONFIG_REASONS
        .iter()
        .map(|reason| {
            let affected: Vec<&&RunSummary> = selection
                .readings
                .iter()
                .filter(|run| run.refusal_reasons.contains(reason))
                .collect();
            let details = affected
                .iter()
                .filter_map(|run| by_run.get(run.run_id.as_str()))
                .flat_map(|report| report.refusals.iter())
                .filter(|refusal| refusal.reason == *reason)
                .filter_map(|refusal| refusal.details.as_deref())
                // Some details were written with a line continuation that kept
                // the indentation; the words are the content.
                .map(|detail| detail.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect();
            ConfigFinding {
                reason: *reason,
                readings: affected.len(),
                of,
                details,
            }
        })
        .collect()
}

fn verification_rows(
    listing: &[RunSummary],
    selection: &Selection<'_>,
    by_run: &BTreeMap<&str, &CampaignReport>,
    verifies: &[StoredVerify],
) -> Vec<VerificationRow> {
    // One row per (campaign, root): a rerun against the same root is the same
    // question, and the listing is newest first.
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut rows = Vec::new();
    for stored in verifies {
        let report = &stored.report;
        let key = (
            report.campaign_id.to_ascii_lowercase(),
            report.merkl_root.to_ascii_lowercase(),
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);

        let row = selection.readings.iter().position(|run| {
            run.campaign
                .campaign_id
                .eq_ignore_ascii_case(&report.campaign_id)
        });
        // Any run of the campaign identifies its type and prices its window.
        let run = listing.iter().find(|run| {
            run.campaign
                .campaign_id
                .eq_ignore_ascii_case(&report.campaign_id)
        });

        let mut classes: BTreeMap<DivergenceClass, usize> = BTreeMap::new();
        for recipient in &report.recipients {
            *classes.entry(recipient.class).or_default() += 1;
        }

        // USD over the verified window: renormalized share × the verified set's
        // share of all rewards × the window's spend.
        let window_spend = run
            .and_then(|run| run.metrics.get(SPEND))
            .and_then(MetricRow::decimal)
            .map(|annual| {
                annual * Decimal::from(report.window.end - report.window.start)
                    / Decimal::from(SECONDS_PER_YEAR)
            });
        let set_share: Option<Decimal> = run
            .and_then(|run| by_run.get(run.run_id.as_str()))
            .map(|full| {
                report
                    .recipients
                    .iter()
                    .filter_map(|verified| {
                        full.recipients
                            .iter()
                            .find(|row| row.address.eq_ignore_ascii_case(&verified.address))
                            .and_then(|row| dec(&row.reward_share))
                    })
                    .sum()
            })
            .filter(|share: &Decimal| *share > Decimal::ZERO);

        let unexplained = report
            .recipients
            .iter()
            .filter(|recipient| recipient.class.is_finding())
            .map(|recipient| {
                let claimed = dec(&recipient.claimed_share);
                let derived = recipient.derived_share.as_deref().and_then(dec);
                let gap = claimed.zip(derived).map(|(c, d)| c - d);
                UnexplainedDivergence {
                    address: recipient.address.clone(),
                    claimed_share: recipient.claimed_share.clone(),
                    derived_share: recipient.derived_share.clone(),
                    relative: gap
                        .zip(derived)
                        .filter(|(_, d)| *d > Decimal::ZERO)
                        .map(|(g, d)| ratio(g / d)),
                    window_usd: gap
                        .zip(set_share)
                        .zip(window_spend)
                        .map(|((g, s), w)| money(g * s * w)),
                }
            })
            .collect();

        rows.push(VerificationRow {
            row,
            kind: run.map(|run| run.campaign.kind.clone()),
            chain_id: report.chain_id,
            window_start: report.window.start,
            window_end: report.window.end,
            merkl_root: report.merkl_root.clone(),
            accrual_cutoff: report.accrual_cutoff,
            tolerance: report.tolerance.clone(),
            recipients_claimed: report.recipients_claimed,
            recipients_measured: report.recipients_measured,
            findings: report.findings,
            agreed: classes
                .get(&DivergenceClass::WithinTolerance)
                .copied()
                .unwrap_or(0),
            explained: classes
                .iter()
                .filter(|(class, _)| {
                    **class != DivergenceClass::WithinTolerance && !class.is_finding()
                })
                .map(|(_, count)| count)
                .sum(),
            wall_seconds: report.wall_seconds,
            classes,
            unexplained,
            output_hash: report.output_hash.clone(),
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fee_range_spans_discounted_floor_to_base() {
        use crate::trust::{Derived, Lineage};
        let spend = MetricRow::from_derived(Derived::exact(
            dec("1000000").unwrap(),
            Lineage::chain_state(1, 1),
        ));
        let fees = fee_model(Some(&spend));
        // 1.5% less 25% = 1.125%; base 3%.
        assert_eq!(fees.annual_fee_low_usd.as_deref(), Some("11250"));
        assert_eq!(fees.annual_fee_high_usd.as_deref(), Some("30000"));
        assert_eq!(fees.fee_per_10m_low_usd, "112500");
        assert_eq!(fees.fee_per_10m_high_usd, "300000");
        assert!(fee_model(None).annual_fee_low_usd.is_none());
    }

    #[test]
    fn the_view_cannot_carry_a_sponsor_identity() {
        // The anonymization is structural: serialize an empty view and check
        // that no identifying field name exists anywhere in its shape.
        let view = platform_view(&[], &Selection::default(), &[], &[], &[]);
        let json = serde_json::to_string(&view).unwrap();
        for forbidden in ["campaign_id", "opportunity_id", "\"name\""] {
            assert!(!json.contains(forbidden), "{forbidden} leaked into {json}");
        }
        let row_fields = serde_json::to_value(OpportunityRow {
            kind: "AAVE_SUPPLY".into(),
            compute_chain_id: 1,
            window_start: 0,
            window_end: 1,
            annualized_spend_usd: None,
            gross_usd: None,
            gross_bound: None,
            equity_usd: None,
            expansion_multiple: None,
            expansion_bound: None,
            cost_per_equity: None,
            cost_per_position: None,
            cost_per_position_bound: None,
            advertised_apr: None,
            recipients: 0,
            recipients_to_half: None,
            top_n: None,
            top_n_share: None,
            coverage_share: "0".into(),
            config_reasons: Vec::new(),
            retention: None,
        })
        .unwrap();
        let keys: Vec<&String> = row_fields.as_object().unwrap().keys().collect();
        assert!(!keys.iter().any(|k| k.contains("campaign") || *k == "name"));
    }
}
