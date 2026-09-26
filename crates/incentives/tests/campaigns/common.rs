//! Fixture loading for the campaign suite.

use std::path::{Path, PathBuf};

use paralens_incentives::fixture::{FixtureChainAccess, FixtureMerklClient, MerklFixture};

/// Per-fixture assertion spec.
///
/// Every field but `campaign_id` is optional, so fixtures stay terse and
/// resistant to benign refactors: absent means "don't check this axis".
#[derive(Debug, serde::Deserialize)]
pub struct Expected {
    pub campaign_id: String,
    #[allow(dead_code)]
    pub category: Option<String>,
    /// Exact recipient count.
    pub recipients_total: Option<usize>,
    /// Metric keys that must be present in the artifact.
    pub metrics_present: Option<Vec<String>>,
    /// Metric keys that must be absent — how a fixture pins a refusal's effect.
    pub metrics_absent: Option<Vec<String>>,
    /// Refusal reasons that must appear, by `Debug` name.
    pub refusal_reasons: Option<Vec<String>>,
    /// Refusal reasons that must NOT appear.
    pub refusal_reasons_absent: Option<Vec<String>>,
    pub finality: Option<String>,
    pub eligibility_gated: Option<bool>,
    pub forwarding_enabled: Option<bool>,
    /// The largest single reward share, as a decimal string, checked to 4 dp.
    pub top_reward_share: Option<String>,
    /// Whether any reported metric was derived by trusting Merkl.
    pub trusts_merkl: Option<bool>,
    /// Bound carried by recipient `campaign_gross`, by `Debug` name — or
    /// `"absent"` when gross is suppressed entirely. Distinguishes "bounded"
    /// from "withheld", which the metric lists cannot.
    pub recipient_gross_bound: Option<String>,
    /// Cohort expectations: who responded and what risk they carry.
    pub cohort: Option<CohortExpected>,
    /// Cohort-mode expectations. Present only on fixtures whose committed
    /// blocks span the baseline and post windows as well as the campaign.
    pub cohort_run: Option<CohortRunExpected>,
    /// Verify-mode expectations. Present only on fixtures that commit the
    /// frozen balances and transfer logs verify mode needs.
    pub verify: Option<VerifyExpected>,
    /// Known-gap fixture: run it, assert invariants, but report rather than
    /// fail on expectation mismatches.
    #[serde(default)]
    pub pending: bool,
    #[allow(dead_code)]
    pub notes: Option<String>,
}

/// Expected cohort behavior for a derive run.
///
/// `concentration_present` and `risk_present` are separate from the values on
/// purpose: a fixture must be able to pin *that a section is absent*, because
/// "no recipient reported a health factor" and "no recipient is at risk" are
/// opposite findings and both would otherwise be an absent number.
#[derive(Debug, serde::Deserialize)]
pub struct CohortExpected {
    pub concentration_present: Option<bool>,
    pub top_n_share: Option<String>,
    pub hhi: Option<String>,
    pub recipients_to_half: Option<usize>,
    pub risk_present: Option<bool>,
    pub risk_measured: Option<usize>,
    pub risk_thin: Option<usize>,
    pub thin_reward_share: Option<String>,
    pub min_health_factor: Option<String>,
}

/// What a cohort run should produce.
#[derive(Debug, serde::Deserialize)]
pub struct CohortRunExpected {
    /// Run options the fixture was recorded with. Default to the engine's own
    /// defaults; a fixture recorded by the CLI (`--top 25`) must say so.
    pub top_recipients: Option<usize>,
    pub window_samples: Option<usize>,
    pub recipients_measured: Option<usize>,
    pub absent_in_baseline: Option<usize>,
    pub retention_is_final: Option<bool>,
    pub weighted_retention: Option<String>,
    /// Per-address `during / baseline`, as a decimal string. `"none"` pins the
    /// no-ratio case an absent baseline produces.
    pub during_vs_baseline: Option<std::collections::BTreeMap<String, String>>,
    /// Per-address `post / during`.
    pub retained_vs_during: Option<std::collections::BTreeMap<String, String>>,
    pub all_anchors_verified: Option<bool>,
    /// `transfer_reconstruction` or `sampled_state`.
    pub method: Option<String>,
    pub samples_per_window: Option<usize>,
    /// Bound on `weighted_retention`, by `Debug` name (`Exact`, `Unknown`, …).
    pub weighted_retention_bound: Option<String>,
    /// Share of the program's total rewards the measured cohort holds.
    pub reward_share_measured: Option<String>,
    /// Cohort refusal reasons that must appear, by `Debug` name.
    pub refusal_reasons: Option<Vec<String>>,
    /// Cohort refusal reasons that must NOT appear.
    pub refusal_reasons_absent: Option<Vec<String>>,
    /// Addresses that must be absent from the measured rows — a recipient whose
    /// reads failed is refused, never reported with a partial mean.
    pub recipients_absent: Option<Vec<String>>,
    /// Whether a sibling campaign paid during the post window — retention is
    /// then "while incentives continued", not "after they stopped".
    pub post_window_incentivized: Option<bool>,
    /// Whether a sibling campaign paid during the baseline window.
    pub baseline_window_incentivized: Option<bool>,
}

/// What a verify run should produce.
#[derive(Debug, serde::Deserialize)]
pub struct VerifyExpected {
    /// Recipients whose divergence nothing explains.
    pub findings: Option<usize>,
    /// Expected divergence class per recipient, by `Debug` name.
    pub classes: Option<std::collections::BTreeMap<String, String>>,
    /// Expected reconstructed share per recipient, as a decimal string.
    pub derived_shares: Option<std::collections::BTreeMap<String, String>>,
    /// Whether every measured recipient's reconstruction passed its I5 anchor.
    pub all_anchors_verified: Option<bool>,
}

/// Everything one fixture directory provides.
pub struct FixtureBundle {
    pub merkl: MerklFixture,
    pub dir: PathBuf,
}

impl FixtureBundle {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(paralens_incentives::fixture::MERKL_FILE);
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("{}: read merkl.json: {error}", dir.display()));
        let merkl = serde_json::from_slice(&bytes)
            .unwrap_or_else(|error| panic!("{}: parse merkl.json: {error}", dir.display()));
        Self {
            merkl,
            dir: dir.to_path_buf(),
        }
    }

    pub fn merkl_client(&self) -> FixtureMerklClient {
        FixtureMerklClient::new(self.dir.clone())
    }

    /// Chain access, when the fixture commits one. A fixture with no
    /// `state.json` exercises the Merkl-only path.
    pub fn chain_access(&self) -> Option<FixtureChainAccess> {
        FixtureChainAccess::load(&self.dir)
            .unwrap_or_else(|error| panic!("{}: {error}", self.dir.display()))
    }
}

/// Read a fixture's expectation spec.
pub fn read_expected(dir: &Path) -> Expected {
    let path = dir.join("expected.json");
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|error| panic!("{}: read expected.json: {error}", dir.display()));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("{}: parse expected.json: {error}", dir.display()))
}

/// Recursively find every directory holding an `expected.json`.
///
/// Sorted, so run order and any failure list are stable across machines.
pub fn discover_fixtures(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut has_expected = false;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|name| name.to_str()) == Some("expected.json") {
                has_expected = true;
            }
        }
        if has_expected {
            found.push(dir);
        }
    }
    found.sort();
    found
}
