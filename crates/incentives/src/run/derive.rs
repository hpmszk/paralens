//! Derive-mode pipeline.
//!
//! Merkl's reward shares are trusted here — this is the only module that mints
//! [`ModeToken<Derive>`], and every metric it produces carries that fact in its
//! lineage. The pipeline refuses rather than guesses at each point where the
//! trust would be unwarranted: non-proportional scoring, a restricted
//! eligibility set, concurrent campaigns sharing one pool's TVL, or a truncated
//! recipient list.

use std::collections::BTreeMap;

use alloy_primitives::Address;
use async_trait::async_trait;
use rust_decimal::Decimal;

use crate::adapters::AdapterError;
use crate::campaign::rules::ScoringRules;
use crate::campaign::window::AnalysisWindow;
use crate::determinism::ContentId;
use crate::economics::efficiency::{annualize, effective_cost_of_capital, spend_reconciles};
use crate::economics::equity::{independent_capital, AccountScope, AccountState, Denomination};
use crate::economics::twa::{time_weighted_average, StepPoint};
use crate::merkl::client::MerklClient;
use crate::merkl::model::{aggregate_rewards, u256_to_decimal_scaled};
use crate::refusal::IncentiveRefusals;
use crate::refusal::{Refusal, RefusalReason, Subject};
use crate::report::artifact::{
    pins, CampaignReport, CampaignSummary, Coverage, MetricRow, RecipientRow,
};
use crate::trust::MerklLineage;
use crate::trust::{Bound, Claimed, Derive, Derived, Lineage, ModeToken};

/// How the pipeline reaches chain state. Abstracted so fixtures can serve it
/// offline.
#[async_trait]
pub trait ChainAccess: Send + Sync {
    fn chain_id(&self) -> u64;

    /// The last block at or before `timestamp`.
    async fn block_at_timestamp(&self, timestamp: i64) -> Result<u64, AdapterError>;

    /// Account-wide collateral and debt for `address` at `block`.
    /// Collateral and debt at `block`.
    ///
    /// `routes` carries every handle the reward rows' `reason` gave for this
    /// recipient — sub-account numbers, liquidity NFT ids. Venues that key by
    /// address alone ignore it; venues where one owner holds many positions sum
    /// over it, because valuing one of twenty-one is not a partial answer, it is
    /// a wrong one.
    async fn leverage(
        &self,
        address: Address,
        routes: &[&str],
        block: u64,
    ) -> Result<AccountState, AdapterError>;

    /// Whether `address` directly holds the incentivized asset at `block`.
    /// `false` means the position sits behind a forwarder and is unreadable.
    async fn holds_incentivized_asset(
        &self,
        address: Address,
        block: u64,
    ) -> Result<bool, AdapterError>;
}

/// Recipient cut for the reported top-N concentration share.
///
/// Ten matches how this market is normally described and how it was measured
/// (median top-10 share ~93%), but the cut is arbitrary by nature — which is
/// why `recipients_to_half` is reported beside it and picks no `n` at all.
pub const CONCENTRATION_TOP_N: usize = 10;

#[derive(Debug, Clone)]
pub struct DeriveOptions {
    pub campaign_id: String,
    /// How many recipients, by reward size, to read chain state for. Rewards
    /// are heavily concentrated — a median top-10 share around 93% — so a small
    /// number covers most of the spend. Coverage is reported, never assumed.
    pub top_recipients: usize,
    /// Equity samples across the window.
    pub samples: usize,
}

impl Default for DeriveOptions {
    fn default() -> Self {
        Self {
            campaign_id: String::new(),
            top_recipients: 25,
            samples: 5,
        }
    }
}

/// Run derive mode end to end.
///
/// # Errors
/// Returns an error only for failures that make the run meaningless — a
/// campaign that cannot be fetched, or a report that cannot be sealed. Anything
/// this crate can describe honestly comes back as a refusal inside the report.
pub async fn execute(
    merkl: &dyn MerklClient,
    chain: Option<&dyn ChainAccess>,
    options: &DeriveOptions,
) -> anyhow::Result<CampaignReport> {
    // Derive mode, and only derive mode, may trust Merkl's numbers.
    let capability = ModeToken::<Derive>::mint();
    let mut refusals: Vec<Refusal> = Vec::new();
    let mut snapshots: Vec<ContentId> = Vec::new();

    let campaign_snapshot = merkl.campaign_by_id(&options.campaign_id).await?;
    snapshots.push(campaign_snapshot.id.clone());
    let campaign = campaign_snapshot.value;

    let opportunity_snapshot = merkl.opportunity(&campaign.opportunity_id).await?;
    snapshots.push(opportunity_snapshot.id.clone());
    let opportunity = opportunity_snapshot.value;

    let rules = ScoringRules::parse(campaign.params.as_deref());
    refusals.extend(rules.refusals(&campaign.campaign_id));
    refusals.extend(rules.advisories(&campaign.campaign_id));

    // Concurrent campaigns over one opportunity share its TVL, so per-campaign
    // shares cannot be multiplied by the pooled figure.
    let siblings_snapshot = merkl
        .campaigns_for_opportunity(&campaign.opportunity_id)
        .await?;
    snapshots.push(siblings_snapshot.id.clone());
    let concurrent = siblings_snapshot
        .value
        .iter()
        .filter(|sibling| {
            sibling.campaign_id != campaign.campaign_id && sibling.overlaps(&campaign)
        })
        .count();
    if concurrent > 0 {
        refusals.push(Refusal::tvl_scope_mismatch(
            &campaign.campaign_id,
            concurrent + 1,
        ));
    }

    let tvl_snapshot = merkl.tvl_records(&campaign.opportunity_id).await?;
    snapshots.push(tvl_snapshot.id.clone());
    let tvl_points: Vec<StepPoint> = tvl_snapshot
        .value
        .iter()
        .filter_map(|record| {
            record
                .unix_seconds()
                .map(|timestamp| StepPoint::new(timestamp, record.representative()))
        })
        .collect();
    let latest_observation = tvl_points.iter().map(|point| point.timestamp).max();

    let window = AnalysisWindow::clamp(
        campaign.start_timestamp,
        campaign.end_timestamp,
        latest_observation,
    );

    let rewards_snapshot = merkl
        .rewards(campaign.distribution_chain_id, &campaign.campaign_id)
        .await?;
    snapshots.push(rewards_snapshot.id.clone());
    let reward_set = rewards_snapshot.value;
    if !reward_set.complete {
        refusals.push(Refusal::reward_set_incomplete(
            &campaign.campaign_id,
            reward_set.rows.len(),
        ));
    }

    let reward_decimals = campaign
        .reward_token
        .as_ref()
        .map_or(18, |token| token.decimals);
    let reward_price = campaign.reward_token.as_ref().and_then(|token| token.price);

    // Shares first, in scaled decimal so the sum cannot overflow.
    // Summed per recipient, not per row: Merkl returns one row per
    // `(recipient, reason)`, and counting those as separate participants
    // understates concentration and double-counts an address's capital.
    let scaled = aggregate_rewards(&reward_set.rows, reward_decimals);

    // Where each recipient's position lives, from its reward rows' `reason`.
    //
    // The handle is venue-neutral: a Dolomite sub-account number and a Uniswap
    // LP token id arrive the same way, and the reader for the campaign's venue
    // interprets it. A recipient can hold in more than one place; the first
    // routed handle wins, because reading one real position beats reading a
    // default that holds nothing. A recipient whose rows are all direct maps to
    // `None` and is read at its own address, as before.
    let routes: std::collections::BTreeMap<String, Vec<String>> = {
        let mut grouped: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
            std::collections::BTreeMap::new();
        for row in &reward_set.rows {
            if let Some(key) = crate::merkl::reason::parse(row.reason.as_deref()).routing_key() {
                grouped
                    .entry(row.recipient.to_ascii_lowercase())
                    .or_default()
                    .insert(key.to_string());
            }
        }
        // A `BTreeSet` gives the caller a sorted, deduplicated list, so a
        // reader summing over it lands on the same total every run.
        grouped
            .into_iter()
            .map(|(address, keys)| (address, keys.into_iter().collect()))
            .collect()
    };
    let total_rewards: Decimal = scaled.iter().map(|(_, amount)| *amount).sum();

    let twa_tvl = time_weighted_average(&tvl_points, &window);

    // An eligibility hook means shares already exclude ineligible periods, so a
    // derived position is eligible-gross and understates the real one.
    let mut gross_bound = if rules.eligibility_gated {
        Bound::Lower
    } else {
        Bound::Exact
    };

    // An eligibility **list** is directional, so it bounds the figure rather
    // than destroying it.
    //
    // `share x TVL` assumes the scored set is the opportunity's whole TVL. A
    // blacklist means some TVL sits in the opportunity while earning no share,
    // so the scored set is smaller than the TVL it is multiplied by and every
    // derived position is *overstated* — an upper bound, which
    // `Bound::ratio` then carries through to make the effective cost a lower
    // one. That is a weaker claim, not an unusable one.
    //
    // Measured across nine live campaigns: four carried a blacklist of 1-5
    // addresses and lost the headline metric entirely to this check, including
    // one where a single blacklisted address out of 172 suppressed it. That is
    // too blunt for a difference the type system can already express.
    if rules.blacklist_len > 0 || rules.whitelist_len > 0 {
        gross_bound = Bound::combine(gross_bound, Bound::Upper);
    }

    // What remains suppresses gross outright, because each breaks the identity
    // in a direction nothing here can name:
    //
    // * non-proportional scoring — a balance cap or a boost severs
    //   `share ~ position` altogether, in either direction depending on where
    //   a recipient sits relative to the cap;
    // * concurrent campaigns — several campaigns share one opportunity's TVL,
    //   so the denominator belongs to no single one of them;
    // * a truncated reward set — shares are renormalized over the rows that
    //   were returned, and the pagination cap can hide an unbounded remainder,
    //   so unlike a 5-address blacklist the overstatement has no ceiling.
    let shares_usable = rules.is_proportional() && concurrent == 0 && reward_set.complete;

    // A chain endpoint that does not serve the campaign's compute chain is
    // dropped before a single read is issued.
    //
    // The guard also exists at reader construction, but this is the one that
    // holds: `ChainAccess` is a trait, a caller can supply any implementation,
    // and the run is the only place that knows both the campaign's compute
    // chain and the endpoint's. Reading through a mismatch is how a Base
    // campaign came to be measured against Ethereum — caught there only because
    // the market id happened not to exist on mainnet. An id that collided would
    // have reported an unrelated market's positions as the campaign's, with
    // correct lineage and a hash that re-derives.
    let chain = match chain {
        Some(access) if access.chain_id() != campaign.compute_chain_id => {
            refusals.push(Refusal::new(
                RefusalReason::UnknownChain,
                Some(Subject::Chain {
                    chain_id: access.chain_id(),
                }),
                format!(
                    "campaign computes on chain {} but chain access serves {}; \
                     no position was read, because reading another chain's contracts \
                     for these ids would describe unrelated positions",
                    campaign.compute_chain_id,
                    access.chain_id()
                ),
            ));
            None
        }
        other => other,
    };

    // Sample blocks across the window for chain reads.
    let mut sample_blocks: Vec<u64> = Vec::new();
    if let Some(chain) = chain {
        for timestamp in sample_timestamps(&window, options.samples) {
            match chain.block_at_timestamp(timestamp).await {
                Ok(block) => sample_blocks.push(block),
                Err(error) => refusals.push(Refusal::new(
                    RefusalReason::StateReadFailed,
                    Some(Subject::Chain {
                        chain_id: chain.chain_id(),
                    }),
                    format!("no block for timestamp {timestamp}: {error}"),
                )),
            }
        }
        sample_blocks.sort_unstable();
        sample_blocks.dedup();
    }

    let measured_limit = options.top_recipients.min(scaled.len());
    let mut recipients: Vec<RecipientRow> = Vec::new();
    // Parallel to `recipients`, for the cohort pass below.
    let mut cohort_shares: Vec<Decimal> = Vec::new();
    let mut cohort_states: Vec<Option<AccountState>> = Vec::new();
    let mut measured_count = 0usize;
    let mut measured_reward = Decimal::ZERO;
    let mut capital_total: Option<Derived<Decimal>> = None;

    // Prices Merkl publishes for the opportunity's tokens, keyed lowercase.
    //
    // Used only to convert a **venue-scoped** position into USD. Merkl is
    // trusted for it, and the lineage of anything derived through it says so.
    let token_prices: std::collections::BTreeMap<String, Decimal> = opportunity
        .tokens
        .iter()
        .filter_map(|token| {
            token
                .price
                .map(|price| (token.address.to_ascii_lowercase(), price))
        })
        .collect();

    for (index, (address, amount)) in scaled.iter().enumerate() {
        let share = if total_rewards > Decimal::ZERO {
            amount.checked_div(total_rewards).unwrap_or(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };

        let mut row_refusals: Vec<Refusal> = Vec::new();

        let mut account_state: Option<AccountState> = None;
        if index < measured_limit {
            if let (Some(chain), Some(block)) = (chain, sample_blocks.last().copied()) {
                match address.parse::<Address>() {
                    Ok(parsed) => {
                        let owned = routes.get(&address.to_ascii_lowercase());
                        let route: Vec<&str> = owned
                            .map(|keys| keys.iter().map(String::as_str).collect())
                            .unwrap_or_default();
                        account_state =
                            read_account(chain, parsed, &route, &sample_blocks, &mut row_refusals)
                                .await;
                        // No readable lending position: distinguish "holds the
                        // asset outright" from "the position is behind a
                        // forwarder", which is unreadable from this address.
                        if account_state.is_none()
                            && matches!(
                                chain.holds_incentivized_asset(parsed, block).await,
                                Ok(false)
                            )
                        {
                            row_refusals.push(Refusal::forwarded_position(address));
                        }
                    }
                    Err(error) => row_refusals.push(Refusal::state_read_failed(
                        address,
                        format!("unparseable address: {error}"),
                    )),
                }
            }
        }

        // Prefer a position that was *read* over one estimated from
        // `share x TVL`.
        //
        // A `CampaignVenue`-scoped reading already **is** the campaign
        // position, measured at the sampled block. The share estimate is a
        // proportional guess that breaks whenever the scored set is not the
        // pool's TVL — which is why concurrent campaigns and eligibility lists
        // suppress or bound it. Reading the position sidesteps both: it needs
        // no denominator, so a pool shared by four campaigns stops being a
        // problem, and it is exact rather than bounded.
        //
        // The reading is denominated in the venue's own token, so it converts
        // to USD only when Merkl publishes a price for that token. Merkl is
        // trusted for the price, and the lineage records it.
        let venue_gross: Option<Derived<Decimal>> = account_state.as_ref().and_then(|state| {
            if state.scope != AccountScope::CampaignVenue {
                return None;
            }
            let token = match &state.denomination {
                Denomination::LoanToken { address, .. } => address.clone(),
                // A venue reading already in USD needs no conversion.
                Denomination::Usd => {
                    return Some(Derived::exact(state.gross, state.lineage()));
                }
            };
            let price = token_prices.get(&token.to_ascii_lowercase())?;
            let claimed = Claimed::new(*price, opportunity_snapshot.id.clone());
            let priced: Derived<Decimal> = claimed.trust(&capability);
            Some(priced.map(Bound::Exact, |p| state.gross * p))
        });

        let campaign_gross = match venue_gross {
            Some(read) => Some(read),
            None => match (shares_usable, twa_tvl) {
                (true, Some(tvl)) => {
                    let claimed = Claimed::new(share, rewards_snapshot.id.clone());
                    Some(claimed.trust(&capability).map(gross_bound, |s| s * tvl))
                }
                _ => None,
            },
        };

        let leverage = account_state.as_ref().and_then(AccountState::leverage);
        let equity_ratio = account_state.as_ref().and_then(AccountState::equity_ratio);
        if account_state.is_some() && equity_ratio.is_none() {
            row_refusals.push(Refusal::equity_non_positive(address));
        }

        let capital = match (campaign_gross.clone(), equity_ratio, &account_state) {
            (Some(gross), Some(ratio), Some(state)) => {
                let ratio_derived = Derived::exact(ratio, state.lineage());
                // Sparse point-in-time sampling has two-sided error, so no
                // directional claim is earned from the sampling itself.
                let capital = independent_capital(gross, ratio_derived, Bound::Unknown);
                measured_count += 1;
                measured_reward += *amount;
                capital_total = Some(match capital_total.take() {
                    Some(running) => running.zip(capital.clone(), Bound::combine, |a, b| a + b),
                    None => capital.clone(),
                });
                Some(capital)
            }
            _ => None,
        };

        recipients.push(RecipientRow {
            address: address.clone(),
            reward_share: share.normalize().to_string(),
            campaign_gross: campaign_gross.map(MetricRow::from_derived),
            account_gross: account_state
                .as_ref()
                .map(|s| s.gross.normalize().to_string()),
            account_debt: account_state
                .as_ref()
                .map(|s| s.debt.normalize().to_string()),
            leverage: leverage.map(|value| value.round_dp(4).normalize().to_string()),
            health_factor: account_state
                .as_ref()
                .and_then(|s| s.health_factor)
                .map(|f| f.round_dp(4).normalize().to_string()),
            independent_capital: capital.map(MetricRow::from_derived),
            refusals: row_refusals,
        });
        cohort_shares.push(share);
        cohort_states.push(account_state);
    }

    // Cohort behavior: who responded, and what capital structure they brought.
    //
    // Concentration covers **every** recipient, not just the sampled ones —
    // reward shares come from Merkl for the whole set, and restricting it to
    // the measured subset would report a concentration of the sample rather
    // than of the program. Risk covers only recipients whose state was read,
    // and reports that count itself.
    let concentration = crate::cohort::concentration(&cohort_shares, CONCENTRATION_TOP_N);
    let risk_inputs: Vec<crate::cohort::RiskInput<'_>> = cohort_states
        .iter()
        .zip(cohort_shares.iter())
        .map(|(state, share)| crate::cohort::RiskInput {
            state: state.as_ref(),
            reward_share: *share,
        })
        .collect();
    let thin_threshold =
        Decimal::from_str_exact(crate::cohort::THIN_HEALTH_FACTOR).unwrap_or(Decimal::ONE);
    let risk = crate::cohort::risk_concentration(&risk_inputs, thin_threshold);

    // Share of the campaign's rewards held by recipients whose chain state was
    // actually read. Reconciles the efficiency ratio's two populations, and is
    // reported on `Coverage` so a reader can see what the figure speaks for.
    let measured_share = if total_rewards > Decimal::ZERO {
        (measured_reward / total_rewards).min(Decimal::ONE)
    } else {
        Decimal::ZERO
    };

    // Headline metrics.
    let mut metrics: BTreeMap<String, MetricRow> = BTreeMap::new();

    if let Some(tvl) = twa_tvl {
        metrics.insert(
            "twa_tvl_usd".to_string(),
            MetricRow::from_derived(Derived::bounded(
                tvl,
                Lineage::trusted_merkl(tvl_snapshot.id.clone()),
                Bound::Exact,
            )),
        );
    }

    // Spend: prefer the emission Merkl reports over the budget.
    //
    // A campaign's `amount` is a *cap*, and under dynamic modes (`MAX_APR` and
    // friends) actual emission tracks TVL rather than the budget — so
    // `budget / window` can overstate real spend by a wide margin. Where Merkl
    // reports a daily rate, that is what was actually paid.
    let budget_usd = u256_to_decimal_scaled(campaign.amount, reward_decimals)
        .zip(reward_price)
        .and_then(|(amount, price)| amount.checked_mul(price));
    let window_days = Decimal::from(window.duration_seconds().max(1))
        .checked_div(Decimal::from(86_400))
        .unwrap_or(Decimal::ONE)
        .max(Decimal::ONE);
    let budget_daily = budget_usd.and_then(|budget| budget.checked_div(window_days));

    let annualized = match opportunity.daily_rewards {
        Some(reported) if reported > Decimal::ZERO => reported.checked_mul(Decimal::from(365)),
        _ => budget_usd.and_then(|spend| annualize(spend, &window)),
    };

    // Record the divergence either way: a budget that does not reconcile with
    // reported emission is worth surfacing even though we no longer rely on it.
    if let (Some(budget_daily), Some(reported)) = (budget_daily, opportunity.daily_rewards) {
        if !spend_reconciles(budget_daily, reported) {
            refusals.push(Refusal::new(
                RefusalReason::SpendUnreconciled,
                Some(Subject::Campaign {
                    campaign_id: campaign.campaign_id.clone(),
                }),
                format!(
                    "budget implies {} USD/day but merkl reports {reported} — emission is \
                     dynamic, so spend is taken from reported emission, not the budget cap",
                    budget_daily.round_dp(2)
                ),
            ));
        }
    }

    if let Some(spend) = annualized {
        let spend_derived = Derived::bounded(
            spend,
            Lineage::trusted_merkl(campaign_snapshot.id.clone()),
            Bound::Exact,
        );
        metrics.insert(
            "annualized_spend_usd".to_string(),
            MetricRow::from_derived(spend_derived.clone()),
        );
        if let Some(capital) = capital_total.clone() {
            metrics.insert(
                "independent_capital_usd".to_string(),
                MetricRow::from_derived(capital.clone()),
            );
            // A cost figure needs a population, not just a share of the
            // rewards. One readable address can clear the coverage floor and
            // still describe a single balance sheet.
            if measured_count < crate::economics::efficiency::MIN_MEASURED_RECIPIENTS {
                refusals.push(Refusal::insufficient_cohort(
                    &campaign.campaign_id,
                    measured_count,
                    crate::economics::efficiency::MIN_MEASURED_RECIPIENTS,
                ));
            } else {
                // The denominator covers only the recipients whose state was read,
                // so the numerator is scaled to the same cohort. Without this the
                // ratio is inflated by 1/coverage — measured live at 19x on a
                // campaign with 5% coverage, and at 1.5e18 on one with none.
                match effective_cost_of_capital(spend_derived, capital, measured_share) {
                    Some(cost) => {
                        metrics.insert(
                            "effective_cost_of_capital".to_string(),
                            MetricRow::from_derived(cost),
                        );
                    }
                    None => refusals.push(Refusal::new(
                        RefusalReason::InsufficientCoverage,
                        Some(Subject::Campaign {
                            campaign_id: campaign.campaign_id.clone(),
                        }),
                        format!(
                            "measured recipients hold {} of rewards, below the {} floor; an \
                         effective-cost figure from this sample would describe the tail \
                         rather than the program",
                            measured_share.round_dp(4).normalize(),
                            crate::economics::efficiency::MIN_COVERAGE_FOR_EFFICIENCY
                        ),
                    )),
                }
            }
        }
    }

    let coverage = Coverage {
        recipients_total: scaled.len(),
        recipients_measured: measured_count,
        reward_share_measured: measured_share.round_dp(6).normalize().to_string(),
        scope: AccountScope::WholeAccount,
    };

    let summary = CampaignSummary {
        campaign_id: campaign.campaign_id.clone(),
        opportunity_id: campaign.opportunity_id.clone(),
        kind: campaign.kind.clone(),
        name: opportunity.name.clone(),
        advertised_apr: opportunity.apr.map(|v| v.normalize().to_string()),
        native_apr: opportunity.native_apr.map(|v| v.normalize().to_string()),
        reward_token: campaign
            .reward_token
            .as_ref()
            .and_then(|token| token.symbol.clone()),
        finality: window.finality,
        eligibility_gated: rules.eligibility_gated,
        forwarding_enabled: rules.forwarding_enabled,
    };

    let run_pins = pins(
        &campaign.campaign_id,
        campaign.compute_chain_id,
        campaign.distribution_chain_id,
        window,
        &rules,
        snapshots,
        sample_blocks,
    );

    Ok(CampaignReport::seal(
        run_pins,
        summary,
        metrics,
        coverage,
        crate::report::artifact::CohortSections {
            concentration,
            risk,
        },
        recipients,
        refusals,
    )?)
}

/// Read an address's state at every sample block, keeping the reading with the
/// lowest equity ratio.
///
/// Choosing the minimum makes the sampling contribution a defensible direction
/// for *capital*: the least-equity observation cannot overstate how much of the
/// position was the address's own money. The bound stays `Unknown` regardless,
/// because sampling can still miss an unwind entirely.
async fn read_account(
    chain: &dyn ChainAccess,
    address: Address,
    routes: &[&str],
    blocks: &[u64],
    refusals: &mut Vec<Refusal>,
) -> Option<AccountState> {
    let mut best: Option<AccountState> = None;
    for block in blocks {
        match chain.leverage(address, routes, *block).await {
            Ok(state) => {
                if state.gross <= Decimal::ZERO {
                    continue;
                }
                let replace = match (&best, state.equity_ratio()) {
                    (None, Some(_)) => true,
                    (Some(current), Some(candidate)) => current
                        .equity_ratio()
                        .is_none_or(|existing| candidate < existing),
                    _ => false,
                };
                if replace {
                    best = Some(state);
                }
            }
            Err(error) => refusals.push(Refusal::state_read_failed(
                format!("{address:#x}"),
                format!("block {block}: {error}"),
            )),
        }
    }
    best
}

/// Evenly spaced sample timestamps across the window, inclusive of both ends.
#[must_use]
fn sample_timestamps(window: &AnalysisWindow, samples: usize) -> Vec<i64> {
    if window.is_empty() {
        return Vec::new();
    }
    let samples = samples.max(1);
    if samples == 1 {
        return vec![window.end];
    }
    let span = window.duration_seconds();
    let last = i64::try_from(samples - 1).unwrap_or(1).max(1);
    let mut out: Vec<i64> = (0..samples)
        .map(|index| {
            let offset = i64::try_from(index).unwrap_or(0);
            window.start + span * offset / last
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_span_the_window_inclusively() {
        let window = AnalysisWindow::clamp(1_000, 2_000, Some(2_000));
        assert_eq!(
            sample_timestamps(&window, 5),
            vec![1_000, 1_250, 1_500, 1_750, 2_000]
        );
    }

    #[test]
    fn a_single_sample_takes_the_window_end() {
        let window = AnalysisWindow::clamp(1_000, 2_000, Some(2_000));
        assert_eq!(sample_timestamps(&window, 1), vec![2_000]);
    }

    #[test]
    fn an_empty_window_yields_no_samples() {
        let window = AnalysisWindow::clamp(1_000, 5_000, None);
        assert!(sample_timestamps(&window, 5).is_empty());
    }
}
