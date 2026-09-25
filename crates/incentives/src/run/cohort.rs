//! Cohort mode: what the rewarded addresses did, before / during / after.
//!
//! The third mode, and the one that answers a different kind of question from
//! the other two. Derive asks what a campaign's spend bought. Verify asks
//! whether Merkl computed what its rules say. This asks what the *participants*
//! did — and, uniquely, it asks it against a baseline.
//!
//! ## What it trusts
//!
//! Balances are reconstructed from `Transfer` logs and anchored against
//! independent `balanceOf` reads, exactly as verify mode does, so every
//! per-recipient figure carries `Lineage::chain_state`.
//!
//! Merkl is trusted for one thing only: **which addresses were rewarded and by
//! how much**, used to rank the cohort and to weight the aggregate. That makes
//! this a derive-family mode, and the aggregate accordingly carries
//! `trusted_merkl` lineage — invariant I8 then forbids presenting it as
//! verification of Merkl, which it is not. A recipient's own window comparison
//! trusts nothing from Merkl but its address.
//!
//! ## What it will not say
//!
//! Nothing here is a causal claim. A recipient whose position was absent before
//! the campaign and gone after it is described exactly that way; whether the
//! campaign *caused* either is an inference the data does not carry, because
//! nothing controls for what else happened in those intervals. See
//! [`crate::cohort::windows`] for the vocabulary this rests on.

use std::collections::BTreeMap;

use alloy_primitives::Address;
use rust_decimal::Decimal;

use crate::campaign::window::AnalysisWindow;
use crate::cohort::windows::{CohortWindows, WindowComparison, RETENTION_HORIZON_SECONDS};
use crate::determinism::{content_id, CanonicalError};
use crate::merkl::client::MerklClient;
use crate::merkl::model::aggregate_rewards;
use crate::positions::anchor::{verify as anchor_verify, AnchorObservation};
use crate::positions::erc20::changes_from_logs;
use crate::positions::series::BalanceSeries;
use crate::refusal::{Refusal, RefusalReason, Subject};
use crate::run::verify::ReconstructionAccess;
use crate::trust::{Derive, Derived, ModeToken};

/// How many recipients to reconstruct, largest reward first.
pub const DEFAULT_TOP_RECIPIENTS: usize = 10;
/// Independent `balanceOf` reads per recipient for the I5 anchor.
pub const DEFAULT_SAMPLES: usize = 4;

/// A timestamp no block will carry, used to ask for the chain's latest block.
///
/// `block_at_timestamp` answers with the last block at or before what it is
/// given, so a time far beyond any chain returns its tip. Year 5000, chosen to
/// stay well inside `i64` arithmetic rather than saturating it.
const CHAIN_TIP_PROBE: i64 = 95_617_584_000;

#[derive(Debug, Clone)]
pub struct CohortOptions {
    pub campaign_id: String,
    pub top_recipients: usize,
    pub samples: usize,
}

impl CohortOptions {
    #[must_use]
    pub fn new(campaign_id: impl Into<String>) -> Self {
        Self {
            campaign_id: campaign_id.into(),
            top_recipients: DEFAULT_TOP_RECIPIENTS,
            samples: DEFAULT_SAMPLES,
        }
    }
}

/// One recipient's behavior across the three windows.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CohortRecipient {
    pub address: String,
    /// Share of the campaign's rewards, as a decimal string.
    pub reward_share: String,
    /// Time-weighted balance in each window, with the ratios between them.
    pub balance: WindowComparison,
    /// Whether the reconstruction reproduced independent chain reads exactly.
    ///
    /// A comparison built on an unverified reconstruction is not evidence of
    /// anything, so this travels with every row rather than being summarized
    /// away.
    pub anchor_verified: bool,
    pub anchor_checks: usize,
}

/// A cohort run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CohortReport {
    pub run_id: String,
    pub campaign_id: String,
    pub chain_id: u64,
    pub windows: CohortWindows,
    /// Whether the retention figures are stable. **False means every
    /// `retained_vs_during` below will move**, because the post window has not
    /// run its full horizon or the campaign itself is still live.
    pub retention_is_final: bool,
    /// Seconds after the campaign end that retention is measured at.
    pub retention_horizon_seconds: i64,
    pub recipients: Vec<CohortRecipient>,
    /// Recipients reconstructed, before any comparison was attempted.
    pub recipients_measured: usize,
    /// Of those, how many held nothing in the baseline window.
    pub absent_in_baseline: usize,
    /// Reward-weighted mean of `retained_vs_during`, as a decimal string.
    ///
    /// `None` when no recipient had a positive during-window balance, or when
    /// retention is not final — publishing a number that moves hourly is worse
    /// than publishing none.
    pub weighted_retention: Option<String>,
    /// Whether `weighted_retention` was computed by trusting Merkl's reward
    /// amounts as weights. Always true when the figure is present; carried
    /// explicitly so I8 is checkable without reconstructing the lineage.
    pub weighted_retention_trusts_merkl: bool,
    pub refusals: Vec<Refusal>,
    pub output_hash: String,
}

impl CohortReport {
    /// Whether this run established anything at all.
    ///
    /// A run with no reconstructed recipients has no findings and no
    /// comparisons — which must not read the same as a run where every
    /// recipient held steady.
    #[must_use]
    pub fn established_anything(&self) -> bool {
        self.recipients_measured > 0
    }
}

#[derive(serde::Serialize)]
struct CohortHashView<'a> {
    campaign_id: &'a str,
    chain_id: u64,
    windows: &'a CohortWindows,
    retention_is_final: bool,
    retention_horizon_seconds: i64,
    recipients: &'a [CohortRecipient],
    recipients_measured: usize,
    absent_in_baseline: usize,
    weighted_retention: &'a Option<String>,
    refusals: &'a [Refusal],
}

/// Run cohort mode for one campaign.
///
/// # Errors
/// Returns an error only when the campaign cannot be fetched or the report
/// cannot be sealed. Everything describable comes back as a refusal.
pub async fn execute(
    merkl: &dyn MerklClient,
    chain: &dyn ReconstructionAccess,
    options: &CohortOptions,
) -> anyhow::Result<CohortReport> {
    // Cohort mode trusts Merkl for the recipient set and the weights, and for
    // nothing else. Minting the token here is the explicit record of that.
    let capability = ModeToken::<Derive>::mint();
    let mut refusals: Vec<Refusal> = Vec::new();

    let campaign_snapshot = merkl.campaign_by_id(&options.campaign_id).await?;
    let campaign = campaign_snapshot.value;
    let opportunity = merkl.opportunity(&campaign.opportunity_id).await?.value;

    // The campaign window is pinned to Merkl's accrual cutoff, exactly as
    // verify mode does: the baseline and post windows are defined relative to
    // it, so an interval measured against the wrong clock would shift all three.
    let root_snapshot = merkl.live_root(campaign.distribution_chain_id).await?;
    let campaign_window = AnalysisWindow::clamp(
        campaign.start_timestamp,
        campaign.end_timestamp,
        Some(root_snapshot.value.end_of_dispute_period),
    );

    // Whether the retention horizon has elapsed is a question for the chain,
    // not the wall clock: asking it keeps a run reproducible, because a fixture
    // answers the same way forever while `now` would not.
    //
    // The question is **how far the chain has got**, which is the timestamp of
    // its latest block — not the timestamp of the block sampled at the horizon.
    // `block_at_timestamp` returns the last block at *or before* the requested
    // time, so the block it returns for the horizon almost always sits a few
    // seconds *below* it. Comparing that against the horizon therefore said
    // "not yet" for every campaign, however long ago it ended: measured on a
    // campaign six days finished, the post window came back one second short
    // and its retention was withheld. Asking for a block far in the future
    // returns the chain's own tip, which is what settles it.
    let observed_now = match chain.block_at_timestamp(CHAIN_TIP_PROBE).await {
        Ok(tip) => chain
            .block_timestamp(tip)
            .await
            .unwrap_or(campaign_window.end),
        Err(_) => campaign_window.end,
    };

    let Some(windows) = CohortWindows::around(campaign_window, observed_now) else {
        refusals.push(Refusal::new(
            RefusalReason::InsufficientFinality,
            Some(Subject::Campaign {
                campaign_id: campaign.campaign_id.clone(),
            }),
            "campaign window is empty; there is no interval to compare against",
        ));
        return seal(
            campaign.campaign_id,
            chain.chain_id(),
            CohortWindows {
                baseline: campaign_window,
                campaign: campaign_window,
                post: campaign_window,
            },
            Vec::new(),
            None,
            refusals,
        );
    };

    let rewards_snapshot = merkl
        .rewards(campaign.distribution_chain_id, &campaign.campaign_id)
        .await?;
    let reward_set = rewards_snapshot.value;
    if !reward_set.complete {
        refusals.push(Refusal::reward_set_incomplete(
            &campaign.campaign_id,
            reward_set.rows.len(),
        ));
    }

    // Only token-holding campaigns can be reconstructed from transfer logs.
    let token: Address = match opportunity.identifier.parse() {
        Ok(token) if campaign.kind == "ERC20LOGPROCESSOR" => token,
        _ => {
            refusals.push(Refusal::unsupported_campaign_type(
                &campaign.campaign_id,
                &campaign.kind,
            ));
            return seal(
                campaign.campaign_id,
                chain.chain_id(),
                windows,
                Vec::new(),
                None,
                refusals,
            );
        }
    };

    let decimals = campaign
        .reward_token
        .as_ref()
        .map_or(18, |token| token.decimals);
    // Summed per recipient, not per row. A duplicated recipient would
    // otherwise be reconstructed twice and its balance added twice to the
    // derived total while the claimed total summed correctly — shifting every
    // renormalized share in the run.
    let mut ranked = aggregate_rewards(&reward_set.rows, decimals);
    ranked.truncate(options.top_recipients);
    let reward_total: Decimal = ranked.iter().map(|(_, amount)| *amount).sum();

    // One reconstruction spans all three windows, so the three integrals share
    // an anchor and a log set — a per-window reconstruction could disagree with
    // itself at the boundaries.
    let Ok(from_block) = chain.block_at_timestamp(windows.baseline.start).await else {
        refusals.push(Refusal::new(
            RefusalReason::InsufficientFinality,
            Some(Subject::Campaign {
                campaign_id: campaign.campaign_id.clone(),
            }),
            "no block at the baseline window start; the chain does not reach back far enough",
        ));
        return seal(
            campaign.campaign_id,
            chain.chain_id(),
            windows,
            Vec::new(),
            None,
            refusals,
        );
    };
    let to_block = match chain.block_at_timestamp(windows.post.end).await {
        Ok(block) => block,
        Err(error) => {
            refusals.push(Refusal::state_read_failed(
                &campaign.campaign_id,
                format!("post-window end block: {error}"),
            ));
            return seal(
                campaign.campaign_id,
                chain.chain_id(),
                windows,
                Vec::new(),
                None,
                refusals,
            );
        }
    };

    let mut recipients: Vec<CohortRecipient> = Vec::new();
    // `(retained ratio, reward weight)` for the aggregate.
    let mut weighted: Vec<(Decimal, Decimal)> = Vec::new();

    for (address, reward) in &ranked {
        let Ok(holder) = address.parse::<Address>() else {
            refusals.push(Refusal::state_read_failed(address, "unparseable address"));
            continue;
        };

        let anchor_balance = match chain.balance_of(token, holder, from_block).await {
            Ok(balance) => balance,
            Err(error) => {
                refusals.push(Refusal::state_read_failed(address, error.to_string()));
                continue;
            }
        };

        let logs = match chain
            .transfer_logs(token, holder, from_block + 1, to_block)
            .await
        {
            Ok(logs) => logs,
            Err(error) => {
                refusals.push(Refusal::state_read_failed(address, error.to_string()));
                continue;
            }
        };
        let series = BalanceSeries::build(
            holder,
            token,
            from_block,
            anchor_balance,
            changes_from_logs(&logs, holder),
        );

        // I5: independent reads must reproduce the reconstruction exactly. A
        // comparison on an unanchored series is not evidence, so the result
        // travels with the row rather than being dropped.
        let mut observations = Vec::new();
        let samples = options.samples.max(1);
        for index in 1..=samples {
            let span = to_block.saturating_sub(from_block);
            let block = from_block + span * (index as u64) / (samples as u64);
            if let Ok(balance) = chain.balance_of(token, holder, block).await {
                observations.push(AnchorObservation { block, balance });
            }
        }
        let anchor = anchor_verify(&series, &observations);

        let mut block_times: BTreeMap<u64, i64> = BTreeMap::new();
        for block in std::iter::once(from_block).chain(series.points.iter().map(|p| p.block)) {
            if let Ok(timestamp) = chain.block_timestamp(block).await {
                block_times.insert(block, timestamp);
            }
        }

        // Each window integrates in `U256`: a real holding across a week
        // overflows a 96-bit decimal, and a swallowed overflow would read as
        // "held nothing" rather than "could not compute".
        let integrate =
            |window: &AnalysisWindow| series.time_weighted_balance(&block_times, window);
        let (Some(baseline), Some(during), Some(post)) = (
            integrate(&windows.baseline),
            integrate(&windows.campaign),
            integrate(&windows.post),
        ) else {
            refusals.push(Refusal::new(
                RefusalReason::StateReadFailed,
                Some(Subject::Recipient {
                    address: address.clone(),
                }),
                "time-weighted balance could not be computed across all three windows",
            ));
            continue;
        };

        let comparison = WindowComparison::from_u256(baseline, during, post);
        let share = reward_total
            .checked_div(Decimal::ONE)
            .filter(|_| reward_total > Decimal::ZERO)
            .and_then(|_| reward.checked_div(reward_total))
            .unwrap_or(Decimal::ZERO);

        if let Some(retained) = comparison
            .retained_vs_during
            .as_deref()
            .and_then(|raw| Decimal::from_str_exact(raw).ok())
        {
            weighted.push((retained, share));
        }

        recipients.push(CohortRecipient {
            address: address.clone(),
            reward_share: share.round_dp(8).normalize().to_string(),
            balance: comparison,
            anchor_verified: anchor.verified(),
            anchor_checks: anchor.checks.len(),
        });
    }

    // Reward-weighted retention, withheld unless the horizon has actually run.
    let weighted_retention = if windows.retention_is_final() {
        weighted_mean(&weighted).map(|mean| {
            // Weights come from Merkl, so the aggregate's lineage records that.
            let claimed = crate::trust::Claimed::new(mean, rewards_snapshot.id.clone());
            let derived: Derived<Decimal> = claimed.trust(&capability);
            let (value, lineage, _) = derived.parts();
            debug_assert!(lineage.trusts_merkl(), "I8: weights came from Merkl");
            value.round_dp(6).normalize().to_string()
        })
    } else {
        refusals.push(Refusal::new(
            RefusalReason::InsufficientFinality,
            Some(Subject::Campaign {
                campaign_id: campaign.campaign_id.clone(),
            }),
            "retention horizon has not elapsed; no aggregate retention is reported",
        ));
        None
    };

    seal(
        campaign.campaign_id,
        chain.chain_id(),
        windows,
        recipients,
        weighted_retention,
        refusals,
    )
}

/// Reward-weighted mean of the retained ratios.
///
/// Weighted rather than plain because a cohort's behavior is dominated by the
/// addresses that hold its money: an unweighted mean lets a dust position that
/// exited entirely count the same as the address holding 70% of the program.
/// Returns `None` when total weight is zero, which is no measurement rather
/// than a retention of zero.
fn weighted_mean(entries: &[(Decimal, Decimal)]) -> Option<Decimal> {
    let total: Decimal = entries.iter().map(|(_, weight)| *weight).sum();
    if total <= Decimal::ZERO {
        return None;
    }
    let sum: Decimal = entries
        .iter()
        .filter_map(|(value, weight)| value.checked_mul(*weight))
        .sum();
    sum.checked_div(total)
}

fn seal(
    campaign_id: String,
    chain_id: u64,
    windows: CohortWindows,
    mut recipients: Vec<CohortRecipient>,
    weighted_retention: Option<String>,
    mut refusals: Vec<Refusal>,
) -> anyhow::Result<CohortReport> {
    // Sorted before hashing: rows arrive from paginated responses and
    // concurrent reads, and an unsorted list would hash differently run to run
    // while describing the same cohort.
    recipients.sort_by(|left, right| left.address.cmp(&right.address));
    refusals.sort_by_key(|refusal| (refusal.reason, format!("{:?}", refusal.subject)));

    let recipients_measured = recipients.len();
    let absent_in_baseline = recipients
        .iter()
        .filter(|row| row.balance.absent_in_baseline)
        .count();
    let retention_is_final = windows.retention_is_final();

    let view = CohortHashView {
        campaign_id: &campaign_id,
        chain_id,
        windows: &windows,
        retention_is_final,
        retention_horizon_seconds: RETENTION_HORIZON_SECONDS,
        recipients: &recipients,
        recipients_measured,
        absent_in_baseline,
        weighted_retention: &weighted_retention,
        refusals: &refusals,
    };
    let output_hash = content_id(&view)
        .map_err(|error: CanonicalError| anyhow::anyhow!("seal cohort report: {error}"))?
        .to_string();
    let run_id = content_id(&(&campaign_id, chain_id, &windows))
        .map_err(|error: CanonicalError| anyhow::anyhow!("cohort run id: {error}"))?
        .to_string();

    Ok(CohortReport {
        run_id,
        campaign_id,
        chain_id,
        windows,
        retention_is_final,
        retention_horizon_seconds: RETENTION_HORIZON_SECONDS,
        recipients,
        recipients_measured,
        absent_in_baseline,
        weighted_retention_trusts_merkl: weighted_retention.is_some(),
        weighted_retention,
        refusals,
        output_hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).expect("decimal")
    }

    #[test]
    fn an_empty_weight_set_is_no_measurement_not_zero_retention() {
        assert!(weighted_mean(&[]).is_none());
        assert!(weighted_mean(&[(dec("0.5"), Decimal::ZERO)]).is_none());
    }

    #[test]
    fn the_mean_is_dominated_by_the_addresses_holding_the_money() {
        // One address holds 90% of the rewards and kept everything; nine dust
        // holders left entirely. An unweighted mean reads 10% retention; what
        // the program actually retained is 90%.
        let mut entries = vec![(Decimal::ONE, dec("0.9"))];
        for _ in 0..9 {
            entries.push((Decimal::ZERO, dec("0.011111")));
        }
        let mean = weighted_mean(&entries).expect("some");
        assert!(mean > dec("0.89"), "{mean}");
    }

    #[test]
    fn full_retention_across_the_cohort_reads_as_one() {
        let entries = vec![(Decimal::ONE, dec("0.5")), (Decimal::ONE, dec("0.5"))];
        assert_eq!(weighted_mean(&entries), Some(Decimal::ONE));
    }

    #[test]
    fn a_cohort_that_fully_exited_reads_as_zero_not_as_absent() {
        let entries = vec![(Decimal::ZERO, dec("0.5")), (Decimal::ZERO, dec("0.5"))];
        assert_eq!(
            weighted_mean(&entries),
            Some(Decimal::ZERO),
            "measured and zero is not the same as unmeasured"
        );
    }
}
