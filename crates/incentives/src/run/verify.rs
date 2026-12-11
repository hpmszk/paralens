//! Verify-mode pipeline.
//!
//! Rebuilds each recipient's time-weighted share from the event log and
//! compares it against what Merkl claimed. **Merkl's numbers are never an
//! input**: this module mints [`ModeToken<Verify>`], and a Merkl claim can be
//! unlocked only by `ModeToken<Derive>` (see [`crate::trust::Merkl`]), so
//! `claim.trust(...)` will not compile here.
//! The only route from a claim to a number is [`Claimed::compare`], which
//! returns a comparison.
//!
//! ## Why shares are renormalized
//!
//! Reconstructing every recipient is affordable only for small campaigns, so a
//! run measures the top N by reward. Comparing a derived share *of the measured
//! subset* against a claimed share *of the whole campaign* would show a
//! divergence for every recipient — an artefact of the sampling, not a finding.
//! Both sides are therefore normalized over the same measured set.

use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};
use async_trait::async_trait;
use rust_decimal::Decimal;

use crate::adapters::rpc::LogEntry;
use crate::adapters::AdapterError;
use crate::campaign::rules::ScoringRules;
use crate::campaign::window::AnalysisWindow;
use crate::determinism::content_id;
use crate::merkl::client::MerklClient;
use crate::merkl::model::aggregate_rewards;
use crate::positions::anchor::{verify as anchor_verify, AnchorObservation, AnchorReport};
use crate::positions::erc20::changes_from_logs;
use crate::positions::series::BalanceSeries;
use crate::refusal::IncentiveRefusals;
use crate::refusal::{Refusal, RefusalReason, Subject};
use crate::seal::Sealed;
use crate::trust::{Claimed, ModeToken, Verify};
use crate::verify::divergence::{
    classify, default_tolerance, tolerance_for, DivergenceClass, DivergenceContext,
};

/// Chain access verify mode needs: logs, balances, and block/time mapping.
#[async_trait]
pub trait ReconstructionAccess: Send + Sync {
    fn chain_id(&self) -> u64;
    async fn block_at_timestamp(&self, timestamp: i64) -> Result<u64, AdapterError>;
    async fn block_timestamp(&self, block: u64) -> Result<i64, AdapterError>;
    async fn balance_of(
        &self,
        token: Address,
        holder: Address,
        block: u64,
    ) -> Result<U256, AdapterError>;
    async fn transfer_logs(
        &self,
        token: Address,
        holder: Address,
        from_block: u64,
        to_block: u64,
    ) -> Result<Vec<LogEntry>, AdapterError>;

    /// A reader for a lending position that cannot be rebuilt from events —
    /// see [`crate::positions::venue`]. Built once per run.
    ///
    /// The default refuses: an access that cannot read venue positions must say
    /// so, because one that answered zero would report every holder as gone.
    ///
    /// # Errors
    /// When this access cannot read the venue, or not on its chain.
    fn venue_reader(
        &self,
        _position: &crate::positions::venue::VenuePosition,
    ) -> Result<Box<dyn crate::positions::venue::VenuePositionReader + '_>, AdapterError> {
        Err(AdapterError::UnknownChain {
            protocol: "venue position reads are not available on this chain access",
            chain_id: self.chain_id(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct VerifyOptions {
    pub campaign_id: String,
    pub top_recipients: usize,
    pub samples: usize,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            campaign_id: String::new(),
            top_recipients: 10,
            samples: 4,
        }
    }
}

/// One recipient's verification outcome.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VerifiedRecipient {
    pub address: String,
    /// Merkl's share, renormalized over the measured set.
    pub claimed_share: String,
    /// Our reconstruction's share of the same set.
    pub derived_share: Option<String>,
    pub divergence: Option<f64>,
    pub class: DivergenceClass,
    pub anchor_checks: usize,
    pub anchor_verified: bool,
}

/// A verify run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VerifyReport {
    pub run_id: String,
    pub campaign_id: String,
    pub chain_id: u64,
    pub window: AnalysisWindow,
    /// The merkle root the claims were read against. Pinning it is what makes a
    /// replay compare against the same numbers rather than whatever Merkl has
    /// published since.
    pub merkl_root: String,
    /// The accrual cutoff the reconstruction integrated to.
    pub accrual_cutoff: i64,
    pub tolerance: String,
    pub recipients: Vec<VerifiedRecipient>,
    /// Recipients whose reward was claimed, before reconstruction was attempted.
    pub recipients_claimed: usize,
    /// Recipients actually reconstructed.
    ///
    /// Reported separately from `findings` on purpose: a run where nothing was
    /// reconstructed has zero findings, and so does a run where everything was
    /// checked and everything agreed. Those are opposite outcomes and must not
    /// render identically.
    pub recipients_measured: usize,
    /// Recipients whose divergence nothing explains. The only findings.
    pub findings: usize,
    pub refusals: Vec<Refusal>,
    pub output_hash: String,
    /// Wall-clock seconds the run took, as the caller measured it.
    ///
    /// Not an input and not in the hash view: it describes this execution, not
    /// the claim being checked, and a replay of the same inputs must seal to
    /// the same hash however long it ran. It is kept because whether a
    /// reconstruction fits inside a distributor's dispute window is a property
    /// of the running time, and that should be a recorded number rather than
    /// an assertion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_seconds: Option<u64>,
}

impl VerifyReport {
    /// Whether anything was actually established.
    ///
    /// `findings == 0` alone means nothing; it is only meaningful when at least
    /// one reconstruction succeeded.
    #[must_use]
    pub fn established_anything(&self) -> bool {
        self.recipients_measured > 0
    }
}

#[derive(serde::Serialize)]
pub struct VerifyHashView<'a> {
    campaign_id: &'a str,
    chain_id: u64,
    recipients_claimed: usize,
    recipients_measured: usize,
    window: &'a AnalysisWindow,
    merkl_root: &'a str,
    accrual_cutoff: i64,
    tolerance: &'a str,
    recipients: &'a [VerifiedRecipient],
    refusals: &'a [Refusal],
}

/// Run verify mode.
///
/// # Errors
/// Returns an error only when the campaign cannot be fetched or the report
/// cannot be sealed. Everything describable comes back as a refusal.
pub async fn execute(
    merkl: &dyn MerklClient,
    chain: &dyn ReconstructionAccess,
    options: &VerifyOptions,
) -> anyhow::Result<VerifyReport> {
    // Verify mode. This token cannot unlock `Claimed::trust`.
    let _mode = ModeToken::<Verify>::new();
    let mut refusals: Vec<Refusal> = Vec::new();

    let campaign_snapshot = merkl.campaign_by_id(&options.campaign_id).await?;
    let campaign = campaign_snapshot.value;
    let opportunity = merkl.opportunity(&campaign.opportunity_id).await?.value;
    let rules = ScoringRules::parse(campaign.params.as_deref());

    // Integrate over the interval the claim actually accrued over.
    //
    // Derive mode clamps to the last TVL observation because it needs TVL
    // history; verify mode must not, because that interval has nothing to do
    // with when Merkl stopped counting. A recipient whose balance moved has a
    // fixed absolute contribution, so a shorter denominator inflates its
    // derived share — precisely the artefact that produced this project's first
    // false finding.
    //
    // `endOfDisputePeriod` is the cutoff, identified empirically: the window
    // length implied by an exited holder's share ratio landed within 40 seconds
    // of it across a 612,040-second span.
    let root_snapshot = merkl.live_root(campaign.distribution_chain_id).await?;
    let window = AnalysisWindow::clamp(
        campaign.start_timestamp,
        campaign.end_timestamp,
        Some(root_snapshot.value.end_of_dispute_period),
    );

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
                window,
                root_snapshot.value.root.clone(),
                root_snapshot.value.end_of_dispute_period,
                distinct_recipients(&reward_set.rows),
                Vec::new(),
                refusals,
            );
        }
    };

    let from_block = chain.block_at_timestamp(window.start).await?;
    let to_block = chain.block_at_timestamp(window.end).await?;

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

    // Reconstruct each measured recipient.
    /// One reconstructed recipient: address, claimed reward, time-weighted
    /// balance, anchor result, holds-directly, balance-changed.
    type Measured = (String, Decimal, U256, AnchorReport, bool, bool, i64);
    let mut measured: Vec<Measured> = Vec::new();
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
        let holds_directly = !anchor_balance.is_zero();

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

        // I5: independent reads must reproduce the reconstruction exactly.
        let mut observations = Vec::new();
        for index in 1..=options.samples.max(1) {
            let span = to_block.saturating_sub(from_block);
            let block = from_block + span * (index as u64) / (options.samples.max(1) as u64);
            if let Ok(balance) = chain.balance_of(token, holder, block).await {
                observations.push(AnchorObservation { block, balance });
            }
        }
        let anchor = anchor_verify(&series, &observations);

        // Timestamps for the blocks the balance actually changed at.
        let mut block_times: BTreeMap<u64, i64> = BTreeMap::new();
        for block in std::iter::once(from_block).chain(series.points.iter().map(|p| p.block)) {
            if let Ok(timestamp) = chain.block_timestamp(block).await {
                block_times.insert(block, timestamp);
            }
        }
        // Integrated in U256: a real holding times a window's worth of seconds
        // overflows a 96-bit decimal, and swallowing that as zero would read as
        // "held nothing" rather than "could not compute".
        let Some(twa) = series.time_weighted_balance(&block_times, &window) else {
            refusals.push(Refusal::new(
                RefusalReason::StateReadFailed,
                Some(Subject::Recipient {
                    address: address.clone(),
                }),
                "time-weighted balance could not be computed over this window",
            ));
            continue;
        };

        // A constant holder's share is unaffected by where a clamped window
        // ends; a mover's is not. That distinction is what keeps window
        // truncation from becoming a catch-all explanation.
        let balance_changed = series.balance_at(to_block) != series.anchor_balance;
        let holding_seconds = series.holding_seconds(&block_times, &window);

        measured.push((
            address.clone(),
            *reward,
            twa,
            anchor,
            holds_directly,
            balance_changed,
            holding_seconds,
        ));
    }

    // Renormalize both sides over the measured set, so sampling is not mistaken
    // for divergence.
    let claimed_total: Decimal = measured.iter().map(|entry| entry.1).sum();
    // Sum in U256. The total is never converted to a decimal: with enough large
    // holders it would exceed the 96-bit range, and the share is computed as a
    // scaled U256 ratio precisely so the only value that ever becomes a
    // `Decimal` is the small one.
    let derived_total = measured
        .iter()
        .try_fold(U256::ZERO, |acc, entry| acc.checked_add(entry.2))
        .unwrap_or(U256::ZERO);
    let mut recipients = Vec::new();
    let mut findings = 0usize;
    let window_provisional = window.finality == crate::campaign::window::Finality::Provisional;
    for (address, reward, twa, anchor, holds_directly, balance_changed, holding_seconds) in
        &measured
    {
        let claimed_share = if claimed_total > Decimal::ZERO {
            reward.checked_div(claimed_total).unwrap_or(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        let derived_share = share_of(*twa, derived_total);

        // The claim is only ever compared, never consumed.
        let claim = Claimed::new(claimed_share, rewards_snapshot.id.clone());
        let divergence = derived_share.map(|derived| {
            let derived_value = crate::trust::Derived::exact(
                derived,
                crate::trust::Lineage::chain_state(chain.chain_id(), to_block),
            );
            claim.compare(&derived_value)
        });

        let gap = derived_share.map_or(Decimal::ZERO, |derived| claimed_share - derived);
        let class = classify(
            gap,
            claimed_share,
            tolerance_for(claimed_share),
            &DivergenceContext {
                anchor: Some(anchor),
                rules: &rules,
                holds_directly: *holds_directly,
                window_provisional,
                balance_changed: *balance_changed,
                holding_seconds: *holding_seconds,
            },
        );
        if class.is_finding() {
            findings += 1;
        }

        recipients.push(VerifiedRecipient {
            address: address.clone(),
            claimed_share: claimed_share.round_dp(8).normalize().to_string(),
            derived_share: derived_share.map(|share| share.round_dp(8).normalize().to_string()),
            divergence: divergence.map(|d| d.delta),
            class,
            anchor_checks: anchor.checks.len(),
            anchor_verified: anchor.verified(),
        });
    }

    let claimed_count = ranked.len();
    seal(
        campaign.campaign_id,
        chain.chain_id(),
        window,
        root_snapshot.value.root.clone(),
        root_snapshot.value.end_of_dispute_period,
        claimed_count,
        recipients,
        refusals,
    )
    .map(|mut report| {
        report.findings = findings;
        report
    })
}

/// Distinct recipients in a reward set.
///
/// Not `rows.len()`: Merkl returns one row per `(recipient, reason)`, so a raw
/// row count overstates how many addresses a campaign actually paid — and this
/// figure is what a reader compares `recipients_measured` against.
fn distinct_recipients(rows: &[crate::merkl::model::RewardRow]) -> usize {
    rows.iter()
        .map(|row| row.recipient.to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>()
        .len()
}

/// Fixed-point scale for computing a share without leaving `U256` too early.
const SHARE_SCALE: u64 = 1_000_000_000_000_000_000;

/// `part / total` as a decimal in `[0, 1]`.
///
/// The division happens in `U256` against a 1e18 scale, so neither operand has
/// to fit a 96-bit decimal — only the quotient does, and a share always will.
fn share_of(part: U256, total: U256) -> Option<Decimal> {
    if total.is_zero() {
        return None;
    }
    let scaled = part.checked_mul(U256::from(SHARE_SCALE))? / total;
    let scale = Decimal::from_str_exact(&SHARE_SCALE.to_string()).ok()?;
    Decimal::from_str_exact(&scaled.to_string())
        .ok()?
        .checked_div(scale)
}

#[allow(clippy::too_many_arguments)]
fn seal(
    campaign_id: String,
    chain_id: u64,
    window: AnalysisWindow,
    merkl_root: String,
    accrual_cutoff: i64,
    recipients_claimed: usize,
    mut recipients: Vec<VerifiedRecipient>,
    mut refusals: Vec<Refusal>,
) -> anyhow::Result<VerifyReport> {
    recipients.sort_by(|left, right| left.address.cmp(&right.address));
    refusals.sort_by_key(|refusal| (refusal.reason, format!("{:?}", refusal.subject)));

    let tolerance = default_tolerance().to_string();
    let recipients_measured = recipients
        .iter()
        .filter(|row| row.derived_share.is_some())
        .count();
    let run_id = content_id(&(&campaign_id, chain_id, &window, &merkl_root))?.to_string();

    let mut report = VerifyReport {
        run_id,
        campaign_id,
        chain_id,
        window,
        merkl_root,
        accrual_cutoff,
        tolerance,
        findings: recipients
            .iter()
            .filter(|row| row.class.is_finding())
            .count(),
        recipients_claimed,
        recipients_measured,
        recipients,
        refusals,
        output_hash: String::new(),
        wall_seconds: None,
    };
    report.output_hash = report.recompute_hash()?;
    Ok(report)
}

impl Sealed for VerifyReport {
    type HashView<'a> = VerifyHashView<'a>;

    fn hash_view(&self) -> VerifyHashView<'_> {
        VerifyHashView {
            campaign_id: &self.campaign_id,
            chain_id: self.chain_id,
            recipients_claimed: self.recipients_claimed,
            recipients_measured: self.recipients_measured,
            window: &self.window,
            merkl_root: &self.merkl_root,
            accrual_cutoff: self.accrual_cutoff,
            tolerance: &self.tolerance,
            recipients: &self.recipients,
            refusals: &self.refusals,
        }
    }

    fn output_hash(&self) -> &str {
        &self.output_hash
    }
}
