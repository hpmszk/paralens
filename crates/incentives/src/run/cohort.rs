//! Cohort mode: what the rewarded addresses did, before / during / after.
//!
//! The third mode, and the one that answers a different kind of question from
//! the other two. Derive asks what a campaign's spend bought. Verify asks
//! whether Merkl computed what its rules say. This asks what the *participants*
//! did — and, uniquely, it asks it against a baseline.
//!
//! ## Two methods, one comparison
//!
//! * **Transfer reconstruction** (`ERC20LOGPROCESSOR`). Balances are rebuilt
//!   from `Transfer` logs and anchored against independent `balanceOf` reads,
//!   exactly as verify mode does, and integrated exactly over each window.
//! * **Sampled state** (Aave supply, Morpho collateral / supply / borrow). A
//!   lending position cannot be rebuilt from events — an aToken accrues with no
//!   `Transfer`, Morpho collateral has no token — so it is *read*, at the
//!   midpoints of equal slices of each window, and each window's figure is the
//!   mean of its reads. Every read is exact; the mean is a sampled estimate of
//!   the time-weighted position, so the aggregate carries [`Bound::Unknown`]
//!   and the report states the method and the sample count.
//!
//! Both produce the same [`WindowComparison`] per recipient in the position's
//! own base units, never priced, so a ratio moves only with the position.
//!
//! ## What it trusts
//!
//! Every per-recipient figure is chain state: a verified reconstruction or a
//! direct read. Runs refuse before reading anything when the chain access does
//! not serve the campaign's compute chain (invariant I10).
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

use alloy_primitives::{Address, U256};
use rust_decimal::Decimal;

use crate::campaign::rules::ScoringRules;
use crate::campaign::window::AnalysisWindow;
use crate::cohort::windows::{
    sample_times, CohortWindows, WindowComparison, RETENTION_HORIZON_SECONDS,
};
use crate::determinism::{content_id, CanonicalError};
use crate::merkl::client::MerklClient;
use crate::merkl::model::aggregate_rewards;
use crate::positions::anchor::{verify as anchor_verify, AnchorObservation};
use crate::positions::erc20::changes_from_logs;
use crate::positions::series::BalanceSeries;
use crate::positions::venue::VenuePosition;
use crate::refusal::{Refusal, RefusalReason, Subject};
use crate::run::verify::ReconstructionAccess;
use crate::trust::{Bound, Derive, Derived, ModeToken};

/// How many recipients to reconstruct, largest reward first.
pub const DEFAULT_TOP_RECIPIENTS: usize = 10;
/// Independent `balanceOf` reads per recipient for the I5 anchor.
pub const DEFAULT_SAMPLES: usize = 4;

/// Point reads per window, per recipient, in sampled-state mode.
///
/// Eight slices put a read every ~21h across a week-long campaign and every 6h
/// across the 48h post window: a single exit shows as a step at most one slice
/// wide, and a run over ten recipients stays under ~250 reads.
pub const DEFAULT_WINDOW_SAMPLES: usize = 8;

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
    /// Point reads per window in sampled-state mode.
    pub window_samples: usize,
}

impl CohortOptions {
    #[must_use]
    pub fn new(campaign_id: impl Into<String>) -> Self {
        Self {
            campaign_id: campaign_id.into(),
            top_recipients: DEFAULT_TOP_RECIPIENTS,
            samples: DEFAULT_SAMPLES,
            window_samples: DEFAULT_WINDOW_SAMPLES,
        }
    }
}

/// Another campaign on the same opportunity that was paying during the
/// baseline or post window.
///
/// Merkl runs most programs as back-to-back weekly campaigns, so the 48 hours
/// after one campaign are usually paid for by the next, and the week before it
/// by the previous one. A retention figure then measures capital that stayed
/// **while incentives continued**, not capital that stayed after they stopped
/// — the same number with the opposite meaning. This is how the report says
/// which it is. A schedule fact taken from Merkl, never a measurement.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConcurrentIncentive {
    pub campaign_id: String,
    /// `baseline` or `post`: which comparison window the campaign overlaps.
    pub window: IncentivizedWindow,
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncentivizedWindow {
    Baseline,
    Post,
}

/// How a cohort run measured its recipients' positions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CohortMethod {
    /// Balances rebuilt from `Transfer` logs, anchored, integrated exactly.
    #[default]
    TransferReconstruction,
    /// Positions read at slice midpoints; each window is the mean of its reads.
    SampledState,
}

impl CohortMethod {
    fn is_transfer(&self) -> bool {
        *self == Self::TransferReconstruction
    }
}

fn is_exact(bound: &Bound) -> bool {
    *bound == Bound::Exact
}

/// `skip_serializing_if` for a borrowed slice field.
fn is_empty_ref<T>(value: &&[T]) -> bool {
    value.is_empty()
}

/// `skip_serializing_if` for a borrowed optional field, whose predicate is
/// handed `&&Option<T>`.
#[allow(clippy::ref_option_ref)]
fn is_none_ref<T>(value: &&Option<T>) -> bool {
    value.is_none()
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
    ///
    /// In sampled-state mode there is no reconstruction: every figure is a
    /// direct read, so this is true and `anchor_checks` is zero; `reads` counts
    /// the reads instead.
    pub anchor_verified: bool,
    pub anchor_checks: usize,
    /// Direct position reads behind this row (sampled-state mode only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<usize>,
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
    /// The bound `weighted_retention` carries: exact for a reconstruction,
    /// `Unknown` for a sampled mean. Omitted when exact, so every run sealed
    /// before sampling existed keeps its hash.
    #[serde(default, skip_serializing_if = "is_exact")]
    pub weighted_retention_bound: Bound,
    /// How positions were measured. Omitted for transfer reconstruction, the
    /// method every earlier run used, for the same reason.
    #[serde(default, skip_serializing_if = "CohortMethod::is_transfer")]
    pub method: CohortMethod,
    /// Reads per window, when sampled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples_per_window: Option<usize>,
    /// The lending position read, when sampled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<VenuePosition>,
    /// Share of the campaign's **total** rewards held by the measured
    /// recipients, as a decimal string — how much of the program the retention
    /// figure speaks for. `reward_share` on each row is renormalized over the
    /// cohort; this is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_share_measured: Option<String>,
    /// Sibling campaigns paying during the baseline or post window. Non-empty
    /// means "after" is not "after incentives stopped" — see
    /// [`ConcurrentIncentive`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concurrent_incentives: Vec<ConcurrentIncentive>,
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

    /// Whether incentives on this opportunity were still being paid during the
    /// post window — in which case retention is not "after incentives stopped".
    #[must_use]
    pub fn post_window_incentivized(&self) -> bool {
        self.concurrent_incentives
            .iter()
            .any(|entry| entry.window == IncentivizedWindow::Post)
    }

    /// Recompute the hash and compare it against the sealed one.
    ///
    /// # Errors
    /// Returns [`CanonicalError`] when canonicalization fails.
    pub fn verify_hash(&self) -> Result<bool, CanonicalError> {
        let view = CohortHashView {
            campaign_id: &self.campaign_id,
            chain_id: self.chain_id,
            windows: &self.windows,
            retention_is_final: self.retention_is_final,
            retention_horizon_seconds: self.retention_horizon_seconds,
            recipients: &self.recipients,
            recipients_measured: self.recipients_measured,
            absent_in_baseline: self.absent_in_baseline,
            weighted_retention: &self.weighted_retention,
            weighted_retention_bound: self.weighted_retention_bound,
            method: self.method,
            samples_per_window: self.samples_per_window,
            position: &self.position,
            reward_share_measured: &self.reward_share_measured,
            concurrent_incentives: &self.concurrent_incentives,
            refusals: &self.refusals,
        };
        Ok(content_id(&view)?.to_string() == self.output_hash)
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
    #[serde(skip_serializing_if = "is_exact")]
    weighted_retention_bound: Bound,
    #[serde(skip_serializing_if = "CohortMethod::is_transfer")]
    method: CohortMethod,
    #[serde(skip_serializing_if = "Option::is_none")]
    samples_per_window: Option<usize>,
    #[serde(skip_serializing_if = "is_none_ref")]
    position: &'a Option<VenuePosition>,
    #[serde(skip_serializing_if = "is_none_ref")]
    reward_share_measured: &'a Option<String>,
    #[serde(skip_serializing_if = "is_empty_ref")]
    concurrent_incentives: &'a [ConcurrentIncentive],
    refusals: &'a [Refusal],
}

/// What a run adds to the base report beyond its recipients: the method it
/// used and how much of the program it covers.
#[derive(Debug, Clone, Default)]
struct Extras {
    method: CohortMethod,
    samples_per_window: Option<usize>,
    position: Option<VenuePosition>,
    weighted_retention_bound: Bound,
    reward_share_measured: Option<String>,
    concurrent_incentives: Vec<ConcurrentIncentive>,
}

/// A measurement's recipients plus the rewards behind them.
struct Measured {
    recipients: Vec<CohortRecipient>,
    /// `(retained ratio, cohort-normalized reward weight)` for the aggregate.
    weighted: Vec<(Decimal, Decimal)>,
    /// Sum of the raw rewards of every recipient that produced a row.
    measured_reward: Decimal,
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

    // I10: never read a chain the campaign does not compute on — not even its
    // tip, which settles whether retention is final. A same-address collision
    // on another chain would report unrelated positions as this cohort's, with
    // lineage that looks right and a hash that re-derives.
    if chain.chain_id() != campaign.compute_chain_id {
        refusals.push(Refusal::new(
            RefusalReason::UnknownChain,
            Some(Subject::Campaign {
                campaign_id: campaign.campaign_id.clone(),
            }),
            format!(
                "campaign computes on chain {} but the chain access serves chain {}; \
                 refusing to read another chain",
                campaign.compute_chain_id,
                chain.chain_id()
            ),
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
            Extras::default(),
        );
    }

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
            Extras::default(),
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

    // Which method measures this campaign's positions. A token-holding campaign
    // is reconstructed from transfers; a lending position is read; anything
    // else is a coverage gap, reported rather than substituted.
    let rules = ScoringRules::parse(campaign.params.as_deref());
    let method = match opportunity.identifier.parse::<Address>() {
        Ok(token) if campaign.kind == "ERC20LOGPROCESSOR" => Method::Transfers(token),
        _ => match VenuePosition::for_campaign(&campaign.kind, &rules) {
            Some(position) => Method::Sampled(position),
            None => {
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
                    Extras::default(),
                );
            }
        },
    };

    let decimals = campaign
        .reward_token
        .as_ref()
        .map_or(18, |token| token.decimals);
    // Summed per recipient, not per row. A duplicated recipient would
    // otherwise be reconstructed twice and its balance added twice to the
    // derived total while the claimed total summed correctly — shifting every
    // renormalized share in the run.
    let all_rewards = aggregate_rewards(&reward_set.rows, decimals);
    let program_total: Decimal = all_rewards.iter().map(|(_, amount)| *amount).sum();
    let mut ranked = all_rewards;
    ranked.truncate(options.top_recipients);
    let reward_total: Decimal = ranked.iter().map(|(_, amount)| *amount).sum();

    let (measured, mut extras) = match method {
        Method::Transfers(token) => {
            match measure_transfers(
                chain,
                &campaign.campaign_id,
                token,
                &windows,
                &ranked,
                reward_total,
                options,
                &mut refusals,
            )
            .await
            {
                Some(measured) => (measured, Extras::default()),
                None => {
                    return seal(
                        campaign.campaign_id,
                        chain.chain_id(),
                        windows,
                        Vec::new(),
                        None,
                        refusals,
                        Extras::default(),
                    );
                }
            }
        }
        Method::Sampled(position) => {
            let samples = options.window_samples.max(1);
            let extras = Extras {
                method: CohortMethod::SampledState,
                samples_per_window: Some(samples),
                position: Some(position.clone()),
                weighted_retention_bound: Bound::Unknown,
                reward_share_measured: None,
                concurrent_incentives: Vec::new(),
            };
            match measure_sampled(
                chain,
                &campaign.campaign_id,
                &position,
                &windows,
                &ranked,
                reward_total,
                samples,
                &mut refusals,
            )
            .await
            {
                Some(measured) => (measured, extras),
                None => {
                    return seal(
                        campaign.campaign_id,
                        chain.chain_id(),
                        windows,
                        Vec::new(),
                        None,
                        refusals,
                        extras,
                    );
                }
            }
        }
    };

    // How much of the program the cohort speaks for, against the whole reward
    // set rather than the ranked slice.
    extras.reward_share_measured = (program_total > Decimal::ZERO
        && !measured.recipients.is_empty())
    .then(|| measured.measured_reward.checked_div(program_total))
    .flatten()
    .map(|share| share.round_dp(6).normalize().to_string());

    // Whether the comparison windows were themselves incentivized, from
    // Merkl's own schedule. A lookup failure is recorded as a refusal rather
    // than read as "nothing else was paying".
    match merkl.campaigns_for_opportunity(&campaign.opportunity_id).await {
        Ok(snapshot) => {
            extras.concurrent_incentives = concurrent_incentives(&campaign.campaign_id, &snapshot.value, &windows);
        }
        Err(error) => refusals.push(Refusal::new(
            RefusalReason::StateReadFailed,
            Some(Subject::Campaign {
                campaign_id: campaign.campaign_id.clone(),
            }),
            format!("could not establish whether other campaigns paid during the comparison windows: {error}"),
        )),
    }

    // Reward-weighted retention, withheld unless the horizon has actually run.
    let weighted_retention = if windows.retention_is_final() {
        weighted_mean(&measured.weighted).map(|mean| {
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
        measured.recipients,
        weighted_retention,
        refusals,
        extras,
    )
}

/// Sibling campaigns that strictly overlap the baseline or post window.
///
/// Strict, as the concurrency check in derive mode is: Merkl's weekly epochs
/// abut, one ending exactly when the next starts, and an epoch that ends at the
/// baseline's end (this campaign's start) *does* pay throughout the baseline,
/// while one that starts at the post window's end pays none of it.
fn concurrent_incentives(
    campaign_id: &str,
    siblings: &[crate::merkl::model::CampaignRow],
    windows: &CohortWindows,
) -> Vec<ConcurrentIncentive> {
    let mut found: Vec<ConcurrentIncentive> = Vec::new();
    for sibling in siblings {
        if sibling.campaign_id.eq_ignore_ascii_case(campaign_id) {
            continue;
        }
        for (window, span) in [
            (IncentivizedWindow::Baseline, windows.baseline),
            (IncentivizedWindow::Post, windows.post),
        ] {
            if sibling.start_timestamp < span.end && span.start < sibling.end_timestamp {
                found.push(ConcurrentIncentive {
                    campaign_id: sibling.campaign_id.clone(),
                    window,
                    start: sibling.start_timestamp,
                    end: sibling.end_timestamp,
                });
            }
        }
    }
    // Sorted so the hash does not depend on the order Merkl listed siblings in.
    found.sort_by(|a, b| {
        (a.start, &a.campaign_id, a.window as u8).cmp(&(b.start, &b.campaign_id, b.window as u8))
    });
    found
}

/// The measurement a campaign's type selects.
enum Method {
    /// Rebuild the holding of this token from its `Transfer` logs.
    Transfers(Address),
    /// Read this lending position at sampled blocks.
    Sampled(VenuePosition),
}

/// A recipient's reward as a share of the ranked cohort's total.
fn cohort_share(reward: Decimal, reward_total: Decimal) -> Decimal {
    reward_total
        .checked_div(Decimal::ONE)
        .filter(|_| reward_total > Decimal::ZERO)
        .and_then(|_| reward.checked_div(reward_total))
        .unwrap_or(Decimal::ZERO)
}

/// Transfer reconstruction: one anchored series per recipient across all three
/// windows, integrated exactly. `None` when the run cannot establish its block
/// range, with the refusal already recorded.
#[allow(clippy::too_many_arguments)]
async fn measure_transfers(
    chain: &dyn ReconstructionAccess,
    campaign_id: &str,
    token: Address,
    windows: &CohortWindows,
    ranked: &[(String, Decimal)],
    reward_total: Decimal,
    options: &CohortOptions,
    refusals: &mut Vec<Refusal>,
) -> Option<Measured> {
    // One reconstruction spans all three windows, so the three integrals share
    // an anchor and a log set — a per-window reconstruction could disagree with
    // itself at the boundaries.
    let Ok(from_block) = chain.block_at_timestamp(windows.baseline.start).await else {
        refusals.push(Refusal::new(
            RefusalReason::InsufficientFinality,
            Some(Subject::Campaign {
                campaign_id: campaign_id.to_string(),
            }),
            "no block at the baseline window start; the chain does not reach back far enough",
        ));
        return None;
    };
    let to_block = match chain.block_at_timestamp(windows.post.end).await {
        Ok(block) => block,
        Err(error) => {
            refusals.push(Refusal::state_read_failed(
                campaign_id,
                format!("post-window end block: {error}"),
            ));
            return None;
        }
    };

    let mut recipients: Vec<CohortRecipient> = Vec::new();
    let mut measured_reward = Decimal::ZERO;
    // `(retained ratio, reward weight)` for the aggregate.
    let mut weighted: Vec<(Decimal, Decimal)> = Vec::new();

    for (address, reward) in ranked {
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
        let share = cohort_share(*reward, reward_total);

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
            reads: None,
        });
        measured_reward += *reward;
    }

    Some(Measured {
        recipients,
        weighted,
        measured_reward,
    })
}

/// Sampled state: read each recipient's lending position at the midpoints of
/// `samples` equal slices of every window, and compare the per-window means.
///
/// The blocks are resolved once and shared by every recipient, so each row is
/// read at exactly the same points in time. A recipient any of whose reads
/// fails is refused and left out entirely — a partial row would compare a
/// mean over some slices against a mean over others. `None` when the sample
/// blocks or the reader cannot be established, with the refusal recorded.
#[allow(clippy::too_many_arguments)]
async fn measure_sampled(
    chain: &dyn ReconstructionAccess,
    campaign_id: &str,
    position: &VenuePosition,
    windows: &CohortWindows,
    ranked: &[(String, Decimal)],
    reward_total: Decimal,
    samples: usize,
    refusals: &mut Vec<Refusal>,
) -> Option<Measured> {
    let mut blocks: [Vec<u64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (slot, window) in [windows.baseline, windows.campaign, windows.post]
        .iter()
        .enumerate()
    {
        for timestamp in sample_times(window, samples) {
            match chain.block_at_timestamp(timestamp).await {
                Ok(block) => blocks[slot].push(block),
                Err(error) => {
                    refusals.push(Refusal::new(
                        RefusalReason::StateReadFailed,
                        Some(Subject::Campaign {
                            campaign_id: campaign_id.to_string(),
                        }),
                        format!("no block at sample time {timestamp}: {error}"),
                    ));
                    return None;
                }
            }
        }
    }

    let reader = match chain.venue_reader(position) {
        Ok(reader) => reader,
        Err(error) => {
            refusals.push(Refusal::new(
                RefusalReason::UnknownChain,
                Some(Subject::Campaign {
                    campaign_id: campaign_id.to_string(),
                }),
                format!("{} cannot be read here: {error}", position.describe()),
            ));
            return None;
        }
    };

    let mut recipients: Vec<CohortRecipient> = Vec::new();
    let mut weighted: Vec<(Decimal, Decimal)> = Vec::new();
    let mut measured_reward = Decimal::ZERO;

    'recipients: for (address, reward) in ranked {
        let Ok(holder) = address.parse::<Address>() else {
            refusals.push(Refusal::state_read_failed(address, "unparseable address"));
            continue;
        };

        // Means stay in `U256`: a real position in base units summed over the
        // slices can exceed `Decimal`'s 96-bit range, and an overflow must read
        // as "could not compute", never as a smaller position.
        let mut means = [U256::ZERO; 3];
        for (slot, window_blocks) in blocks.iter().enumerate() {
            let mut sum = U256::ZERO;
            for block in window_blocks {
                match reader.position(holder, *block).await {
                    Ok(amount) => match sum.checked_add(amount) {
                        Some(next) => sum = next,
                        None => {
                            refusals.push(Refusal::state_read_failed(
                                address,
                                "summed position overflowed U256",
                            ));
                            continue 'recipients;
                        }
                    },
                    Err(error) => {
                        refusals.push(Refusal::state_read_failed(
                            address,
                            format!("{} at block {block}: {error}", position.describe()),
                        ));
                        continue 'recipients;
                    }
                }
            }
            means[slot] = sum / U256::from(window_blocks.len().max(1));
        }

        let comparison = WindowComparison::from_u256(means[0], means[1], means[2]);
        let share = cohort_share(*reward, reward_total);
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
            anchor_verified: true,
            anchor_checks: 0,
            reads: Some(blocks.iter().map(Vec::len).sum()),
        });
        measured_reward += *reward;
    }

    Some(Measured {
        recipients,
        weighted,
        measured_reward,
    })
}

/// What a report cites about a campaign's retention: one cohort run, reduced to
/// the figures and caveats a reader needs beside it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RetentionSummary {
    pub cohort_run_id: String,
    /// Reward-weighted retention; `None` when the run published none.
    pub weighted_retention: Option<String>,
    pub bound: Bound,
    pub method: CohortMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples_per_window: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<VenuePosition>,
    pub recipients_measured: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_share_measured: Option<String>,
    pub retention_is_final: bool,
    pub retention_horizon_seconds: i64,
    /// When the post window ends.
    pub post_window_end: i64,
    /// The next campaign was already paying during the post window.
    pub post_window_incentivized: bool,
    /// A previous campaign was paying during the baseline window.
    pub baseline_window_incentivized: bool,
    pub concurrent_incentives: Vec<ConcurrentIncentive>,
}

impl CohortReport {
    #[must_use]
    pub fn retention_summary(&self) -> RetentionSummary {
        RetentionSummary {
            cohort_run_id: self.run_id.clone(),
            weighted_retention: self.weighted_retention.clone(),
            bound: self.weighted_retention_bound,
            method: self.method,
            samples_per_window: self.samples_per_window,
            position: self.position.clone(),
            recipients_measured: self.recipients_measured,
            reward_share_measured: self.reward_share_measured.clone(),
            retention_is_final: self.retention_is_final,
            retention_horizon_seconds: self.retention_horizon_seconds,
            post_window_end: self.windows.post.end,
            post_window_incentivized: self.post_window_incentivized(),
            baseline_window_incentivized: self
                .concurrent_incentives
                .iter()
                .any(|entry| entry.window == IncentivizedWindow::Baseline),
            concurrent_incentives: self.concurrent_incentives.clone(),
        }
    }
}

/// The cohort run a report should cite: the newest **final** run that
/// measured anything and published a retention figure.
///
/// `stored` must be newest-write-first, as the store returns it. A provisional
/// run moves by the hour and a run that measured nobody established nothing;
/// citing either would put a number beside a campaign that it does not
/// support.
#[must_use]
pub fn citable_cohort(stored: &[crate::store::StoredCohort]) -> Option<&CohortReport> {
    stored.iter().map(|entry| &entry.report).find(|report| {
        report.retention_is_final
            && report.established_anything()
            && report.weighted_retention.is_some()
    })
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
    extras: Extras,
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
        weighted_retention_bound: extras.weighted_retention_bound,
        method: extras.method,
        samples_per_window: extras.samples_per_window,
        position: &extras.position,
        reward_share_measured: &extras.reward_share_measured,
        concurrent_incentives: &extras.concurrent_incentives,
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
        weighted_retention_bound: extras.weighted_retention_bound,
        method: extras.method,
        samples_per_window: extras.samples_per_window,
        position: extras.position,
        reward_share_measured: extras.reward_share_measured,
        concurrent_incentives: extras.concurrent_incentives,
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

    fn windows() -> CohortWindows {
        use crate::campaign::window::Finality;
        let w = |start, end| AnalysisWindow {
            start,
            end,
            finality: Finality::Final,
        };
        CohortWindows {
            baseline: w(0, 1000),
            campaign: w(1000, 2000),
            post: w(2000, 174_800),
        }
    }

    #[test]
    fn a_transfer_report_serializes_without_any_sampled_field() {
        // Every cohort run sealed before sampled state existed carries none of
        // these keys. A transfer-mode report must not grow them either, or the
        // hash view would change for identical inputs.
        let report = seal(
            "0xcamp".into(),
            1,
            windows(),
            Vec::new(),
            None,
            Vec::new(),
            Extras::default(),
        )
        .expect("seal");
        let value = serde_json::to_value(&report).expect("json");
        for key in [
            "method",
            "samples_per_window",
            "position",
            "weighted_retention_bound",
            "reward_share_measured",
        ] {
            assert!(value.get(key).is_none(), "{key} must be omitted");
        }
    }

    #[test]
    fn a_report_sealed_before_sampling_existed_still_deserializes() {
        let report = seal(
            "0xcamp".into(),
            1,
            windows(),
            Vec::new(),
            None,
            Vec::new(),
            Extras::default(),
        )
        .expect("seal");
        let legacy = serde_json::to_string(&report).expect("json");
        let back: CohortReport = serde_json::from_str(&legacy).expect("legacy shape parses");
        assert_eq!(back.method, CohortMethod::TransferReconstruction);
        assert_eq!(back.weighted_retention_bound, Bound::Exact);
        assert_eq!(back.position, None);
        assert_eq!(back.output_hash, report.output_hash);
    }

    #[test]
    fn a_sealed_report_verifies_and_a_tampered_one_does_not() {
        let report = seal(
            "0xcamp".into(),
            1,
            windows(),
            Vec::new(),
            Some("0.5".into()),
            Vec::new(),
            Extras::default(),
        )
        .expect("seal");
        assert!(report.verify_hash().expect("verify"));
        let mut tampered = report.clone();
        tampered.weighted_retention = Some("0.9".into());
        assert!(!tampered.verify_hash().expect("verify"));
    }

    #[test]
    fn a_sampled_report_states_its_method_bound_and_position() {
        let position = VenuePosition::MorphoMarket {
            market: "0x54cf9be57fdfa6457a660991907434ff9d295c465a603a50126ff647d50b7354".into(),
            role: crate::positions::venue::MorphoRole::Collateral,
            decimals: Some(18),
        };
        let extras = Extras {
            method: CohortMethod::SampledState,
            samples_per_window: Some(8),
            position: Some(position.clone()),
            weighted_retention_bound: Bound::Unknown,
            reward_share_measured: Some("0.9".into()),
            concurrent_incentives: Vec::new(),
        };
        let report = seal(
            "0xcamp".into(),
            1,
            windows(),
            Vec::new(),
            None,
            Vec::new(),
            extras,
        )
        .expect("seal");
        let value = serde_json::to_value(&report).expect("json");
        assert_eq!(value["method"], "sampled_state");
        assert_eq!(value["samples_per_window"], 8);
        assert_eq!(value["weighted_retention_bound"], "unknown");
        assert_eq!(value["position"]["kind"], "morpho_market");
        assert_eq!(value["position"]["role"], "collateral");
        assert_eq!(value["reward_share_measured"], "0.9");

        // The method is inside the hash: the same recipients measured by a
        // different method are a different artifact.
        let transfer = seal(
            "0xcamp".into(),
            1,
            windows(),
            Vec::new(),
            None,
            Vec::new(),
            Extras::default(),
        )
        .expect("seal");
        assert_ne!(report.output_hash, transfer.output_hash);
    }

    fn sibling(id: &str, start: i64, end: i64) -> crate::merkl::model::CampaignRow {
        serde_json::from_value(serde_json::json!({
            "campaignId": id, "computeChainId": 1, "distributionChainId": 1,
            "type": "AAVE_SUPPLY", "opportunityId": "op", "amount": "1",
            "startTimestamp": start, "endTimestamp": end,
        }))
        .expect("campaign row")
    }

    #[test]
    fn weekly_epochs_on_either_side_mark_both_windows_incentivized() {
        // Baseline 0-1000, campaign 1000-2000, post 2000-174800. The previous
        // epoch ends exactly at the campaign start and the next starts exactly
        // at its end — Merkl's abutting re-up shape.
        let found = concurrent_incentives(
            "0xthis",
            &[
                sibling("0xthis", 1000, 2000),
                sibling("0xprev", 0, 1000),
                sibling("0xnext", 2000, 3000),
            ],
            &windows(),
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].campaign_id, "0xprev");
        assert_eq!(found[0].window, IncentivizedWindow::Baseline);
        assert_eq!(found[1].campaign_id, "0xnext");
        assert_eq!(found[1].window, IncentivizedWindow::Post);
    }

    #[test]
    fn an_epoch_that_only_touches_a_window_edge_does_not_count() {
        // Ends exactly when the baseline starts; starts exactly when the post
        // window ends: neither pays for a single second of either window.
        let found = concurrent_incentives(
            "0xthis",
            &[
                sibling("0xolder", -1000, 0),
                sibling("0xlater", 174_800, 200_000),
            ],
            &windows(),
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_long_sibling_spanning_everything_marks_both_windows() {
        let found = concurrent_incentives("0xthis", &[sibling("0xlong", -5, 500_000)], &windows());
        let windows: Vec<_> = found.iter().map(|entry| entry.window).collect();
        assert_eq!(
            windows,
            vec![IncentivizedWindow::Baseline, IncentivizedWindow::Post]
        );
    }

    #[test]
    fn only_a_final_run_that_measured_something_is_citable() {
        use crate::store::StoredCohort;
        let recipient = CohortRecipient {
            address: "0xa".into(),
            reward_share: "1".into(),
            balance: WindowComparison::new(Decimal::ONE, Decimal::ONE, Decimal::ONE),
            anchor_verified: true,
            anchor_checks: 0,
            reads: Some(24),
        };
        let make = |retention: Option<&str>, recipients: Vec<CohortRecipient>| {
            seal(
                "0xcamp".into(),
                1,
                windows(),
                recipients,
                retention.map(str::to_owned),
                Vec::new(),
                Extras::default(),
            )
            .expect("seal")
        };
        let mut provisional = make(Some("0.5"), vec![recipient.clone()]);
        provisional.retention_is_final = false;
        let empty = make(None, Vec::new());
        let good = make(Some("0.9"), vec![recipient]);

        // Newest first: the provisional and empty runs are newer but not citable.
        let stored = vec![
            StoredCohort {
                report: provisional,
                stored_at: Some(3),
            },
            StoredCohort {
                report: empty,
                stored_at: Some(2),
            },
            StoredCohort {
                report: good.clone(),
                stored_at: Some(1),
            },
        ];
        let cited = citable_cohort(&stored).expect("a citable run");
        assert_eq!(cited.run_id, good.run_id);
        assert_eq!(
            cited.retention_summary().weighted_retention.as_deref(),
            Some("0.9")
        );
        assert!(citable_cohort(&stored[..2]).is_none());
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
