//! Hermetic campaign suite.
//!
//! Every fixture is a real campaign frozen to disk — Merkl responses and chain
//! reads both — so the whole suite runs with **zero network and zero
//! environment variables**, the property that makes the core corpus worth
//! trusting. Adding coverage is a no-code operation: drop a directory with
//! `merkl.json`, optionally `state.json`, and `expected.json`.
//!
//! Run: `cargo test -p paralens-incentives --test campaigns -- --nocapture`

mod common;
mod invariants;

use std::path::Path;

use rust_decimal::Decimal;

use paralens_incentives::report::artifact::CampaignReport;
use paralens_incentives::run::derive::{execute, ChainAccess, DeriveOptions};

use common::{discover_fixtures, read_expected, Expected, FixtureBundle};

async fn derive(bundle: &FixtureBundle, expected: &Expected) -> CampaignReport {
    let merkl = bundle.merkl_client();
    let chain = bundle.chain_access();
    let chain_ref: Option<&dyn ChainAccess> = chain.as_ref().map(|c| c as &dyn ChainAccess);

    execute(
        &merkl,
        chain_ref,
        &DeriveOptions {
            campaign_id: expected.campaign_id.clone(),
            ..DeriveOptions::default()
        },
    )
    .await
    .unwrap_or_else(|error| panic!("{}: derive failed: {error:#}", bundle.dir.display()))
}

fn check_expectations(report: &CampaignReport, expected: &Expected) -> Vec<String> {
    let mut errors = Vec::new();

    if let Some(want) = expected.recipients_total {
        let got = report.coverage.recipients_total;
        if got != want {
            errors.push(format!("recipients_total: expected {want}, got {got}"));
        }
    }

    for name in expected.metrics_present.iter().flatten() {
        if !report.metrics.contains_key(name) {
            errors.push(format!("metrics_present: `{name}` is missing"));
        }
    }
    for name in expected.metrics_absent.iter().flatten() {
        if report.metrics.contains_key(name) {
            errors.push(format!("metrics_absent: `{name}` is present"));
        }
    }

    let reasons: Vec<String> = report
        .refusals
        .iter()
        .map(|refusal| format!("{:?}", refusal.reason))
        .collect();
    for want in expected.refusal_reasons.iter().flatten() {
        if !reasons.contains(want) {
            errors.push(format!(
                "refusal_reasons: `{want}` missing (got {reasons:?})"
            ));
        }
    }
    for unwanted in expected.refusal_reasons_absent.iter().flatten() {
        if reasons.contains(unwanted) {
            errors.push(format!("refusal_reasons_absent: `{unwanted}` was emitted"));
        }
    }

    if let Some(want) = &expected.finality {
        let got = format!("{:?}", report.campaign.finality);
        if &got != want {
            errors.push(format!("finality: expected {want}, got {got}"));
        }
    }
    if let Some(want) = expected.eligibility_gated {
        let got = report.campaign.eligibility_gated;
        if got != want {
            errors.push(format!("eligibility_gated: expected {want}, got {got}"));
        }
    }
    if let Some(want) = expected.forwarding_enabled {
        let got = report.campaign.forwarding_enabled;
        if got != want {
            errors.push(format!("forwarding_enabled: expected {want}, got {got}"));
        }
    }
    if let Some(want) = expected.trusts_merkl {
        let got = report.trusts_merkl();
        if got != want {
            errors.push(format!("trusts_merkl: expected {want}, got {got}"));
        }
    }

    if let Some(want) = &expected.top_reward_share {
        let want = Decimal::from_str_exact(want).expect("top_reward_share is a decimal");
        let got = report
            .recipients
            .iter()
            .filter_map(|row| Decimal::from_str_exact(&row.reward_share).ok())
            .max()
            .unwrap_or(Decimal::ZERO);
        if got.round_dp(4) != want.round_dp(4) {
            errors.push(format!(
                "top_reward_share: expected {want}, got {}",
                got.round_dp(4)
            ));
        }
    }

    errors
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn campaigns_derive_and_hold_invariants() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("campaigns");
    let fixtures = discover_fixtures(&root);

    if fixtures.is_empty() {
        eprintln!("campaigns: no fixtures yet under {}", root.display());
        return;
    }

    let mut failures: Vec<String> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut passed = 0usize;

    for dir in &fixtures {
        let label = dir.strip_prefix(&root).unwrap_or(dir).display().to_string();
        let expected = read_expected(dir);
        let bundle = FixtureBundle::load(dir);
        let report = derive(&bundle, &expected).await;

        // Non-negotiable, and checked even for pending fixtures.
        invariants::assert_invariants(&report, &bundle, &label);

        // Determinism: the same inputs must produce the same artifact.
        let again = derive(&bundle, &expected).await;
        assert_eq!(
            report.output_hash, again.output_hash,
            "[{label}] I6: two runs over identical inputs disagree"
        );

        // Dev affordance: `INCENTIVES_FIXTURE_DUMP=1` renders each fixture's
        // report, which is how a new fixture's expectations get written from
        // verified output rather than guessed.
        if std::env::var("INCENTIVES_FIXTURE_DUMP").is_ok() {
            eprintln!("=== {label} ===");
            eprintln!("{}", paralens_incentives::report::render::render(&report));
        }

        let errors = check_expectations(&report, &expected);
        if errors.is_empty() {
            passed += 1;
        } else if expected.pending {
            pending.push(format!("[pending] {label}:\n    {}", errors.join("\n    ")));
        } else {
            failures.push(format!("[FAIL] {label}:\n    {}", errors.join("\n    ")));
        }
    }

    eprintln!(
        "campaigns: {} fixtures, {passed} passed, {} pending, {} failed",
        fixtures.len(),
        pending.len(),
        failures.len()
    );
    for note in &pending {
        eprintln!("{note}");
    }

    assert!(
        failures.is_empty(),
        "campaign regressions:\n{}",
        failures.join("\n")
    );
}
