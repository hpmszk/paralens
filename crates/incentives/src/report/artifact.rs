//! The run artifact: every number, with its bound, its provenance, and the
//! pinned inputs needed to re-derive it.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::campaign::rules::ScoringRules;
use crate::campaign::window::{AnalysisWindow, Finality};
use crate::cohort::{Concentration, RiskConcentration};
use crate::determinism::{content_id, CanonicalError, ContentId};
use crate::economics::equity::AccountScope;
use crate::refusal::Refusal;
use crate::seal::Sealed;
use crate::trust::MerklLineage;
use crate::trust::{Bound, Derived, Lineage};

/// Metric layer version. Bumping it invalidates computed metrics without
/// touching archived inputs.
pub const METRIC_VERSION: u32 = 2;

/// Adapter layer version. Bumping it invalidates state reads.
pub const ADAPTER_VERSION: u32 = 1;

/// Everything a replay needs to reproduce this run exactly.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunPins {
    pub campaign_id: String,
    pub compute_chain_id: u64,
    pub distribution_chain_id: u64,
    pub window: AnalysisWindow,
    pub metric_version: u32,
    pub adapter_version: u32,
    /// Content ids of every Merkl body consumed, sorted.
    pub merkl_snapshots: Vec<String>,
    /// Blocks at which chain state was sampled, sorted.
    pub state_blocks: Vec<u64>,
    pub params_digest: String,
}

/// One reported number, inseparable from its bound and provenance.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MetricRow {
    pub value: String,
    pub bound: Bound,
    pub lineage: Lineage,
}

impl MetricRow {
    /// The only constructor from a computed value. Consumes the [`Derived`] by
    /// value, so the serialization boundary physically cannot emit a number
    /// without its bound and lineage — invariant I8 as a construction
    /// guarantee rather than a runtime check.
    #[must_use]
    pub fn from_derived(derived: Derived<Decimal>) -> Self {
        let (value, lineage, bound) = derived.parts();
        Self {
            value: value.normalize().to_string(),
            bound,
            lineage,
        }
    }

    /// Parse the stored value back to an exact decimal.
    #[must_use]
    pub fn decimal(&self) -> Option<Decimal> {
        Decimal::from_str_exact(&self.value).ok()
    }
}

/// How much of the campaign the leverage reading actually covers.
///
/// Reported rather than assumed: recipients behind a forwarder hold no position
/// this read can see, so a headline figure derived from the rest must say what
/// share of the rewards it speaks for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Coverage {
    pub recipients_total: usize,
    pub recipients_measured: usize,
    /// Share of total rewards held by measured recipients, as a decimal string.
    pub reward_share_measured: String,
    pub scope: AccountScope,
}

/// The cohort sections of a report, grouped so `seal` keeps a manageable
/// signature as behavioral analysis grows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CohortSections {
    pub concentration: Option<Concentration>,
    pub risk: Option<RiskConcentration>,
}

/// One recipient's derived position.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecipientRow {
    pub address: String,
    /// Share of the campaign's rewards, as a decimal string.
    pub reward_share: String,
    pub campaign_gross: Option<MetricRow>,
    pub account_gross: Option<String>,
    pub account_debt: Option<String>,
    pub leverage: Option<String>,
    /// Aave's own health factor at the sampled block, when the reader reports
    /// one. Absent means unmeasured, never safe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_factor: Option<String>,
    pub independent_capital: Option<MetricRow>,
    pub refusals: Vec<Refusal>,
}

/// Campaign facts as reported, for context in the artifact.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CampaignSummary {
    pub campaign_id: String,
    pub opportunity_id: String,
    pub kind: String,
    pub name: String,
    pub advertised_apr: Option<String>,
    pub native_apr: Option<String>,
    pub reward_token: Option<String>,
    pub finality: Finality,
    pub eligibility_gated: bool,
    pub forwarding_enabled: bool,
}

/// The complete run.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CampaignReport {
    /// Content id of [`RunPins`]. Deterministic: the same pinned inputs always
    /// produce the same run id, which is what makes replay verifiable.
    pub run_id: String,
    pub pins: RunPins,
    pub campaign: CampaignSummary,
    /// Headline metrics, keyed by name so the set can grow without reshaping
    /// the artifact. `BTreeMap` for deterministic serialization order.
    pub metrics: BTreeMap<String, MetricRow>,
    pub coverage: Coverage,
    /// Who actually responded: reward concentration across the recipient set.
    ///
    /// `None` when no recipient held a positive share — an absence of
    /// measurement, not an evenly distributed campaign. Computed from Merkl's
    /// published rewards, so it describes the distribution Merkl published and
    /// under invariant I8 must never be presented as verifying it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concentration: Option<Concentration>,
    /// How much of the rewarded capital sits near its liquidation boundary.
    ///
    /// `None` when no recipient reported a health factor. A description of the
    /// cohort's balance sheets, not a prediction about them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<RiskConcentration>,
    pub recipients: Vec<RecipientRow>,
    pub refusals: Vec<Refusal>,
    /// blake3 over the canonical form of everything above.
    pub output_hash: String,
}

/// A run as it appears in a list.
///
/// The full artifact carries every recipient and every lineage source, which is
/// what a reader needs when examining one campaign and pure weight when
/// scanning sixty. This projection keeps the parts that decide whether a run is
/// worth opening — and keeps each headline number attached to its [`Bound`], so
/// a list view cannot present an unbounded figure as a settled one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunSummary {
    pub run_id: String,
    pub output_hash: String,
    pub campaign: CampaignSummary,
    pub compute_chain_id: u64,
    pub distribution_chain_id: u64,
    pub window: AnalysisWindow,
    pub metric_version: u32,
    pub adapter_version: u32,
    /// Headline metrics, verbatim from the run. Absent keys are absent
    /// measurements: a campaign with no `effective_cost_of_capital` was refused
    /// one, and the refusal list says why.
    pub metrics: BTreeMap<String, MetricRow>,
    pub coverage: Coverage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concentration: Option<Concentration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<RiskConcentration>,
    /// When the store wrote this run, in unix seconds.
    ///
    /// Filled by the [`crate::store::RunStore`], not by [`CampaignReport::summarize`]:
    /// a run's identity is its pinned inputs, and the time it happened to be
    /// produced is the store's metadata about it. Keeping it out of the
    /// artifact is what lets `seal` stay a pure function of its inputs.
    ///
    /// `None` when the backend cannot report one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored_at: Option<i64>,
    pub recipient_count: usize,
    /// Capital structure behind the measured positions.
    ///
    /// Carried on the summary because a listing already has the recipient rows
    /// in hand — the file backend deserializes the whole report to project it —
    /// so computing it here costs nothing, and a caller that needs composition
    /// across every campaign no longer fetches every run to get it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition: Option<crate::economics::composition::CapitalComposition>,
    /// Campaign-level refusal reasons, deduplicated. The full artifact keeps
    /// every refusal with its subject and detail.
    pub refusal_reasons: Vec<crate::refusal::RefusalReason>,
    pub refusal_count: usize,
    /// Whether any reported metric was computed by trusting Merkl, so a list
    /// view can carry the same I8 qualifier the detail view does.
    pub trusts_merkl: bool,
}

/// Borrowing view used to hash a report without including the hash itself.
///
/// Mirrors [`paralens_txn::registry`]'s snapshot-id approach: enumerate the hashed
/// fields explicitly, so adding a field to the report is a deliberate decision
/// about whether it participates in identity.
#[derive(serde::Serialize)]
pub struct ReportHashView<'a> {
    pins: &'a RunPins,
    campaign: &'a CampaignSummary,
    metrics: &'a BTreeMap<String, MetricRow>,
    coverage: &'a Coverage,
    // Cohort sections participate in identity: two runs that describe the same
    // campaign with different concentration are different runs.
    concentration: &'a Option<Concentration>,
    risk: &'a Option<RiskConcentration>,
    recipients: &'a [RecipientRow],
    refusals: &'a [Refusal],
}

/// The hash view as it stood before the cohort sections were added. Used only
/// to verify runs sealed then; nothing seals under it.
#[derive(serde::Serialize)]
struct LegacyReportHashView<'a> {
    pins: &'a RunPins,
    campaign: &'a CampaignSummary,
    metrics: &'a BTreeMap<String, MetricRow>,
    coverage: &'a Coverage,
    recipients: &'a [RecipientRow],
    refusals: &'a [Refusal],
}

impl CampaignReport {
    /// Assemble a report and seal it with its output hash.
    ///
    /// # Errors
    /// Returns [`CanonicalError`] when the report cannot be canonicalized.
    pub fn seal(
        pins: RunPins,
        campaign: CampaignSummary,
        metrics: BTreeMap<String, MetricRow>,
        coverage: Coverage,
        cohort: CohortSections,
        mut recipients: Vec<RecipientRow>,
        mut refusals: Vec<Refusal>,
    ) -> Result<Self, CanonicalError> {
        let CohortSections {
            concentration,
            risk,
        } = cohort;
        // Sort before hashing: recipients arrive from paginated responses and
        // concurrent state reads, and an unsorted list would hash differently
        // run to run while describing the same campaign.
        recipients.sort_by(|left, right| left.address.cmp(&right.address));
        refusals.sort_by_key(|refusal| (refusal.reason, format!("{:?}", refusal.subject)));

        let run_id = content_id(&pins)?.to_string();
        let mut report = Self {
            run_id,
            pins,
            campaign,
            metrics,
            coverage,
            concentration,
            risk,
            recipients,
            refusals,
            output_hash: String::new(),
        };
        report.output_hash = report.recompute_hash()?;
        Ok(report)
    }

    /// Project this run into its list form.
    #[must_use]
    pub fn summarize(&self) -> RunSummary {
        let mut refusal_reasons: Vec<_> =
            self.refusals.iter().map(|refusal| refusal.reason).collect();
        refusal_reasons.sort_unstable();
        refusal_reasons.dedup();

        RunSummary {
            run_id: self.run_id.clone(),
            output_hash: self.output_hash.clone(),
            campaign: self.campaign.clone(),
            compute_chain_id: self.pins.compute_chain_id,
            distribution_chain_id: self.pins.distribution_chain_id,
            window: self.pins.window,
            metric_version: self.pins.metric_version,
            adapter_version: self.pins.adapter_version,
            metrics: self.metrics.clone(),
            coverage: self.coverage.clone(),
            concentration: self.concentration.clone(),
            risk: self.risk.clone(),
            stored_at: None,
            recipient_count: self.recipients.len(),
            composition: crate::economics::composition::capital_composition(
                &self.recipients,
                &self.coverage,
                Decimal::from_str_exact(crate::cohort::THIN_HEALTH_FACTOR).unwrap_or(Decimal::ONE),
                self.metrics.get(crate::economics::rollup::SPEND),
            ),
            refusal_reasons,
            refusal_count: self.refusals.len(),
            trusts_merkl: self.trusts_merkl(),
        }
    }

    /// Whether any reported metric was computed by trusting Merkl.
    #[must_use]
    pub fn trusts_merkl(&self) -> bool {
        self.metrics
            .values()
            .any(|metric| metric.lineage.trusts_merkl())
    }
}

impl Sealed for CampaignReport {
    type HashView<'a> = ReportHashView<'a>;

    fn hash_view(&self) -> ReportHashView<'_> {
        ReportHashView {
            pins: &self.pins,
            campaign: &self.campaign,
            metrics: &self.metrics,
            coverage: &self.coverage,
            concentration: &self.concentration,
            risk: &self.risk,
            recipients: &self.recipients,
            refusals: &self.refusals,
        }
    }

    fn output_hash(&self) -> &str {
        &self.output_hash
    }

    /// Runs sealed before the cohort sections existed (29dc88e) hashed a view
    /// with no `concentration` or `risk` key at all, where today's view writes
    /// `null`. For a report with neither section the two layouts describe
    /// identical content, so either is a valid seal; a report that carries
    /// either section can only have been sealed under the current layout and
    /// gets no second chance.
    fn matches_legacy_seal(&self) -> Result<bool, CanonicalError> {
        if self.concentration.is_some() || self.risk.is_some() {
            return Ok(false);
        }
        let legacy = LegacyReportHashView {
            pins: &self.pins,
            campaign: &self.campaign,
            metrics: &self.metrics,
            coverage: &self.coverage,
            recipients: &self.recipients,
            refusals: &self.refusals,
        };
        Ok(content_id(&legacy)?.to_string() == self.output_hash)
    }
}

/// Convenience: build the pins for a run.
#[must_use]
pub fn pins(
    campaign_id: &str,
    compute_chain_id: u64,
    distribution_chain_id: u64,
    window: AnalysisWindow,
    rules: &ScoringRules,
    mut merkl_snapshots: Vec<ContentId>,
    mut state_blocks: Vec<u64>,
) -> RunPins {
    merkl_snapshots.sort();
    merkl_snapshots.dedup();
    state_blocks.sort_unstable();
    state_blocks.dedup();
    RunPins {
        campaign_id: campaign_id.to_string(),
        compute_chain_id,
        distribution_chain_id,
        window,
        metric_version: METRIC_VERSION,
        adapter_version: ADAPTER_VERSION,
        merkl_snapshots: merkl_snapshots
            .into_iter()
            .map(|id| id.to_string())
            .collect(),
        state_blocks,
        params_digest: rules.params_digest.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pins() -> RunPins {
        RunPins {
            campaign_id: "0xabc".into(),
            compute_chain_id: 1,
            distribution_chain_id: 1,
            window: AnalysisWindow::clamp(1_000, 2_000, Some(2_000)),
            metric_version: METRIC_VERSION,
            adapter_version: ADAPTER_VERSION,
            merkl_snapshots: vec!["blake3:a".into()],
            state_blocks: vec![100],
            params_digest: "blake3:p".into(),
        }
    }

    fn sample_summary() -> CampaignSummary {
        CampaignSummary {
            campaign_id: "0xabc".into(),
            opportunity_id: "op".into(),
            kind: "AAVE_SUPPLY".into(),
            name: "Lend USDe on Aave".into(),
            advertised_apr: Some("4.75".into()),
            native_apr: Some("0.63".into()),
            reward_token: Some("aEthUSDe".into()),
            finality: Finality::Final,
            eligibility_gated: true,
            forwarding_enabled: true,
        }
    }

    fn sample_coverage() -> Coverage {
        Coverage {
            recipients_total: 2,
            recipients_measured: 1,
            reward_share_measured: "0.9".into(),
            scope: AccountScope::WholeAccount,
        }
    }

    fn recipient(address: &str) -> RecipientRow {
        RecipientRow {
            address: address.into(),
            reward_share: "0.5".into(),
            campaign_gross: None,
            account_gross: None,
            account_debt: None,
            leverage: None,
            health_factor: None,
            independent_capital: None,
            refusals: Vec::new(),
        }
    }

    fn seal_with(recipients: Vec<RecipientRow>) -> CampaignReport {
        CampaignReport::seal(
            sample_pins(),
            sample_summary(),
            BTreeMap::new(),
            sample_coverage(),
            CohortSections::default(),
            recipients,
            Vec::new(),
        )
        .expect("seal")
    }

    #[test]
    fn output_hash_is_recipient_order_independent() {
        // I6: recipients arrive from paginated fetches and concurrent reads, so
        // input order must not reach the hash.
        let ascending = seal_with(vec![recipient("0xa"), recipient("0xb")]);
        let descending = seal_with(vec![recipient("0xb"), recipient("0xa")]);
        assert_eq!(ascending.output_hash, descending.output_hash);
        assert_eq!(ascending.run_id, descending.run_id);
    }

    #[test]
    fn output_hash_is_reproducible() {
        let first = seal_with(vec![recipient("0xa")]);
        let second = seal_with(vec![recipient("0xa")]);
        assert_eq!(first.output_hash, second.output_hash);
        assert!(first.verify_hash().expect("verify"));
    }

    #[test]
    fn output_hash_changes_when_content_changes() {
        let one = seal_with(vec![recipient("0xa")]);
        let mut changed = recipient("0xa");
        changed.reward_share = "0.6".into();
        let two = seal_with(vec![changed]);
        assert_ne!(one.output_hash, two.output_hash);
    }

    #[test]
    fn run_id_tracks_the_pins_not_the_results() {
        // Replay resolves by run id, so the same pinned inputs must always
        // yield the same id even before results are known.
        let one = seal_with(vec![recipient("0xa")]);
        let two = seal_with(vec![recipient("0xb")]);
        assert_eq!(one.run_id, two.run_id);
        assert_ne!(one.output_hash, two.output_hash);
    }

    #[test]
    fn tampering_is_detected_by_verify_hash() {
        let mut report = seal_with(vec![recipient("0xa")]);
        report.recipients[0].reward_share = "0.99".into();
        assert!(!report.verify_hash().expect("verify"));
    }

    #[test]
    fn metric_rows_carry_bound_and_lineage_from_construction() {
        let derived = Derived::bounded(Decimal::from(42), Lineage::chain_state(1, 7), Bound::Upper);
        let row = MetricRow::from_derived(derived);
        assert_eq!(row.bound, Bound::Upper);
        assert!(!row.lineage.is_empty());
        assert_eq!(row.decimal(), Some(Decimal::from(42)));
    }

    #[test]
    fn a_report_round_trips_through_json_unchanged() {
        let report = seal_with(vec![recipient("0xa")]);
        let bytes = serde_json::to_vec(&report).expect("serialize");
        let back: CampaignReport = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(report, back);
        assert!(back.verify_hash().expect("verify"));
    }
}
