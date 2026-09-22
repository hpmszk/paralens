//! Verify-mode pipeline.
//!
//! Rebuilds each recipient's time-weighted share from the event log and
//! compares it against what Merkl claimed. **Merkl's numbers are never an
//! input**: this module mints [`ModeToken<Verify>`], which does not satisfy
//! [`crate::trust::TrustsMerkl`], so `claim.trust(...)` will not compile here.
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
use crate::economics::twa::time_weighted_average;
use crate::merkl::client::MerklClient;
use crate::merkl::model::u256_to_decimal_scaled;
use crate::positions::anchor::{verify as anchor_verify, AnchorObservation, AnchorReport};
use crate::positions::erc20::changes_from_logs;
use crate::positions::series::BalanceSeries;
use crate::refusal::Refusal;
use crate::trust::{Claimed, ModeToken, Verify};
use crate::verify::divergence::{classify, default_tolerance, DivergenceClass, DivergenceContext};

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
    pub tolerance: String,
    pub recipients: Vec<VerifiedRecipient>,
    /// Recipients whose divergence nothing explains. The only findings.
    pub findings: usize,
    pub refusals: Vec<Refusal>,
    pub output_hash: String,
}

#[derive(serde::Serialize)]
struct VerifyHashView<'a> {
    campaign_id: &'a str,
    chain_id: u64,
    window: &'a AnalysisWindow,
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

    let tvl = merkl.tvl_records(&campaign.opportunity_id).await?.value;
    let latest = tvl.iter().filter_map(|record| record.unix_seconds()).max();
    let window = AnalysisWindow::clamp(campaign.start_timestamp, campaign.end_timestamp, latest);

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
    let mut ranked: Vec<(String, Decimal)> = reward_set
        .rows
        .iter()
        .filter_map(|row| {
            u256_to_decimal_scaled(row.amount, decimals)
                .map(|amount| (row.recipient.clone(), amount))
        })
        .collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    ranked.truncate(options.top_recipients);

    // Reconstruct each measured recipient.
    let mut measured: Vec<(String, Decimal, Decimal, AnchorReport, bool)> = Vec::new();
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
        let twa = time_weighted_average(&series.step_points(&block_times, &window), &window)
            .unwrap_or(Decimal::ZERO);

        measured.push((address.clone(), *reward, twa, anchor, holds_directly));
    }

    // Renormalize both sides over the measured set, so sampling is not mistaken
    // for divergence.
    let claimed_total: Decimal = measured.iter().map(|entry| entry.1).sum();
    let derived_total: Decimal = measured.iter().map(|entry| entry.2).sum();
    let tolerance = default_tolerance();

    let mut recipients = Vec::new();
    let mut findings = 0usize;
    for (address, reward, twa, anchor, holds_directly) in &measured {
        let claimed_share = if claimed_total > Decimal::ZERO {
            reward.checked_div(claimed_total).unwrap_or(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        let derived_share = (derived_total > Decimal::ZERO)
            .then(|| twa.checked_div(derived_total).unwrap_or(Decimal::ZERO));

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
            tolerance,
            &DivergenceContext {
                anchor: Some(anchor),
                rules: &rules,
                holds_directly: *holds_directly,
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

    seal(
        campaign.campaign_id,
        chain.chain_id(),
        window,
        recipients,
        refusals,
    )
    .map(|mut report| {
        report.findings = findings;
        report
    })
}

fn seal(
    campaign_id: String,
    chain_id: u64,
    window: AnalysisWindow,
    mut recipients: Vec<VerifiedRecipient>,
    mut refusals: Vec<Refusal>,
) -> anyhow::Result<VerifyReport> {
    recipients.sort_by(|left, right| left.address.cmp(&right.address));
    refusals.sort_by_key(|refusal| (refusal.reason, format!("{:?}", refusal.subject)));

    let tolerance = default_tolerance().to_string();
    let view = VerifyHashView {
        campaign_id: &campaign_id,
        chain_id,
        window: &window,
        tolerance: &tolerance,
        recipients: &recipients,
        refusals: &refusals,
    };
    let output_hash = content_id(&view)?.to_string();
    let run_id = content_id(&(&campaign_id, chain_id, &window))?.to_string();

    Ok(VerifyReport {
        run_id,
        campaign_id,
        chain_id,
        window,
        tolerance,
        findings: recipients
            .iter()
            .filter(|row| row.class.is_finding())
            .count(),
        recipients,
        refusals,
        output_hash,
    })
}
