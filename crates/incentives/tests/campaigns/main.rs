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
use paralens_incentives::run::verify::{
    execute as execute_verify, ReconstructionAccess, VerifyOptions,
};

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

/// Run verify mode and check its expectations.
///
/// Only fixtures that commit frozen balances and transfer logs can be verified;
/// the rest exercise derive mode alone.
async fn check_verify(bundle: &FixtureBundle, expected: &Expected) -> Vec<String> {
    let Some(want) = &expected.verify else {
        return Vec::new();
    };
    let Some(chain) = bundle.chain_access() else {
        return vec!["verify: expectations present but fixture has no state.json".to_string()];
    };

    let merkl = bundle.merkl_client();
    let report = execute_verify(
        &merkl,
        &chain as &dyn ReconstructionAccess,
        &VerifyOptions {
            campaign_id: expected.campaign_id.clone(),
            ..VerifyOptions::default()
        },
    )
    .await
    .unwrap_or_else(|error| panic!("{}: verify failed: {error:#}", bundle.dir.display()));

    let mut errors = Vec::new();

    if let Some(findings) = want.findings {
        if report.findings != findings {
            errors.push(format!(
                "verify.findings: expected {findings}, got {}",
                report.findings
            ));
        }
    }

    for (address, class) in want.classes.iter().flatten() {
        match report
            .recipients
            .iter()
            .find(|row| row.address.eq_ignore_ascii_case(address))
        {
            Some(row) => {
                let got = format!("{:?}", row.class);
                if &got != class {
                    errors.push(format!(
                        "verify.classes[{address}]: expected {class}, got {got}"
                    ));
                }
            }
            None => errors.push(format!("verify.classes[{address}]: recipient absent")),
        }
    }

    for (address, share) in want.derived_shares.iter().flatten() {
        match report
            .recipients
            .iter()
            .find(|row| row.address.eq_ignore_ascii_case(address))
        {
            Some(row) => {
                let got = row.derived_share.clone().unwrap_or_else(|| "none".into());
                if &got != share {
                    errors.push(format!(
                        "verify.derived_shares[{address}]: expected {share}, got {got}"
                    ));
                }
            }
            None => errors.push(format!(
                "verify.derived_shares[{address}]: recipient absent"
            )),
        }
    }

    if let Some(want_verified) = want.all_anchors_verified {
        let got = report.recipients.iter().all(|row| row.anchor_verified);
        if got != want_verified {
            errors.push(format!(
                "verify.all_anchors_verified: expected {want_verified}, got {got}"
            ));
        }
    }

    errors
}

/// Run cohort mode and check its expectations.
///
/// Only fixtures whose committed blocks span the baseline and post windows can
/// run this — the other fixtures stop at the campaign end, and measuring a
/// baseline against blocks that do not exist would be worse than not measuring.
async fn check_cohort_run(bundle: &FixtureBundle, expected: &Expected) -> Vec<String> {
    let Some(want) = &expected.cohort_run else {
        return Vec::new();
    };
    let Some(chain) = bundle.chain_access() else {
        return vec!["cohort_run: expectations present but fixture has no state.json".to_string()];
    };

    let merkl = bundle.merkl_client();
    let mut options =
        paralens_incentives::run::cohort::CohortOptions::new(expected.campaign_id.clone());
    if let Some(n) = want.top_recipients {
        options.top_recipients = n;
    }
    if let Some(n) = want.window_samples {
        options.window_samples = n;
    }
    let report = paralens_incentives::run::cohort::execute(
        &merkl,
        &chain as &dyn ReconstructionAccess,
        &options,
    )
    .await
    .unwrap_or_else(|error| panic!("{}: cohort failed: {error:#}", bundle.dir.display()));

    let mut errors = Vec::new();

    if let Some(n) = want.recipients_measured {
        if report.recipients_measured != n {
            errors.push(format!(
                "cohort_run.recipients_measured: expected {n}, got {}",
                report.recipients_measured
            ));
        }
    }
    if let Some(n) = want.absent_in_baseline {
        if report.absent_in_baseline != n {
            errors.push(format!(
                "cohort_run.absent_in_baseline: expected {n}, got {}",
                report.absent_in_baseline
            ));
        }
    }
    if let Some(flag) = want.retention_is_final {
        if report.retention_is_final != flag {
            errors.push(format!(
                "cohort_run.retention_is_final: expected {flag}, got {}",
                report.retention_is_final
            ));
        }
    }
    if let Some(value) = &want.weighted_retention {
        let got = report
            .weighted_retention
            .clone()
            .unwrap_or_else(|| "none".into());
        if &got != value {
            errors.push(format!(
                "cohort_run.weighted_retention: expected {value}, got {got}"
            ));
        }
    }

    let per_address = |label: &str,
                       wanted: Option<&std::collections::BTreeMap<String, String>>,
                       pick: fn(&paralens_incentives::run::cohort::CohortRecipient) -> String,
                       errors: &mut Vec<String>| {
        for (address, value) in wanted.into_iter().flatten() {
            match report
                .recipients
                .iter()
                .find(|row| row.address.eq_ignore_ascii_case(address))
            {
                Some(row) => {
                    let got = pick(row);
                    if &got != value {
                        errors.push(format!(
                            "cohort_run.{label}[{address}]: expected {value}, got {got}"
                        ));
                    }
                }
                None => errors.push(format!("cohort_run.{label}[{address}]: recipient absent")),
            }
        }
    };

    per_address(
        "during_vs_baseline",
        want.during_vs_baseline.as_ref(),
        |row| {
            row.balance
                .during_vs_baseline
                .clone()
                .unwrap_or_else(|| "none".into())
        },
        &mut errors,
    );
    per_address(
        "retained_vs_during",
        want.retained_vs_during.as_ref(),
        |row| {
            row.balance
                .retained_vs_during
                .clone()
                .unwrap_or_else(|| "none".into())
        },
        &mut errors,
    );

    if let Some(flag) = want.all_anchors_verified {
        let got = report.recipients.iter().all(|row| row.anchor_verified);
        if got != flag {
            errors.push(format!(
                "cohort_run.all_anchors_verified: expected {flag}, got {got}"
            ));
        }
    }

    if let Some(method) = &want.method {
        let got = serde_json::to_value(report.method)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        if &got != method {
            errors.push(format!("cohort_run.method: expected {method}, got {got}"));
        }
    }
    if let Some(n) = want.samples_per_window {
        if report.samples_per_window != Some(n) {
            errors.push(format!(
                "cohort_run.samples_per_window: expected {n}, got {:?}",
                report.samples_per_window
            ));
        }
    }
    if let Some(bound) = &want.weighted_retention_bound {
        let got = format!("{:?}", report.weighted_retention_bound);
        if &got != bound {
            errors.push(format!(
                "cohort_run.weighted_retention_bound: expected {bound}, got {got}"
            ));
        }
    }
    if let Some(value) = &want.reward_share_measured {
        let got = report
            .reward_share_measured
            .clone()
            .unwrap_or_else(|| "none".into());
        if &got != value {
            errors.push(format!(
                "cohort_run.reward_share_measured: expected {value}, got {got}"
            ));
        }
    }
    let reasons: Vec<String> = report
        .refusals
        .iter()
        .map(|refusal| format!("{:?}", refusal.reason))
        .collect();
    for reason in want.refusal_reasons.iter().flatten() {
        if !reasons.contains(reason) {
            errors.push(format!(
                "cohort_run.refusal_reasons: expected {reason}, got {reasons:?}"
            ));
        }
    }
    for reason in want.refusal_reasons_absent.iter().flatten() {
        if reasons.contains(reason) {
            errors.push(format!(
                "cohort_run.refusal_reasons_absent: {reason} must not appear, got {reasons:?}"
            ));
        }
    }
    for address in want.recipients_absent.iter().flatten() {
        if report
            .recipients
            .iter()
            .any(|row| row.address.eq_ignore_ascii_case(address))
        {
            errors.push(format!(
                "cohort_run.recipients_absent: {address} must not have a measured row"
            ));
        }
    }

    for (label, want_flag, window) in [
        (
            "post_window_incentivized",
            want.post_window_incentivized,
            paralens_incentives::run::cohort::IncentivizedWindow::Post,
        ),
        (
            "baseline_window_incentivized",
            want.baseline_window_incentivized,
            paralens_incentives::run::cohort::IncentivizedWindow::Baseline,
        ),
    ] {
        if let Some(flag) = want_flag {
            let got = report
                .concurrent_incentives
                .iter()
                .any(|entry| entry.window == window);
            if got != flag {
                errors.push(format!("cohort_run.{label}: expected {flag}, got {got}"));
            }
        }
    }

    // Determinism: a second run must seal to the same hash.
    let again = paralens_incentives::run::cohort::execute(
        &merkl,
        &chain as &dyn ReconstructionAccess,
        &options,
    )
    .await
    .unwrap_or_else(|error| panic!("{}: cohort replay failed: {error:#}", bundle.dir.display()));
    if again.output_hash != report.output_hash {
        errors.push("cohort_run: output_hash is not reproducible across runs".to_string());
    }

    errors
}

fn check_expectations(report: &CampaignReport, expected: &Expected) -> Vec<String> {
    let mut errors = Vec::new();

    if let Some(cohort) = &expected.cohort {
        check_cohort(report, cohort, &mut errors);
    }

    if let Some(want) = &expected.recipient_gross_bound {
        let got = report
            .recipients
            .iter()
            .find_map(|row| row.campaign_gross.as_ref())
            .map_or_else(|| "absent".to_string(), |g| format!("{:?}", g.bound));
        if &got != want {
            errors.push(format!("recipient_gross_bound: expected {want}, got {got}"));
        }
    }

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

        let mut errors = check_expectations(&report, &expected);
        errors.extend(check_verify(&bundle, &expected).await);
        errors.extend(check_cohort_run(&bundle, &expected).await);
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

/// Compare a run's cohort sections against a fixture's expectations.
fn check_cohort(
    report: &CampaignReport,
    expected: &crate::common::CohortExpected,
    errors: &mut Vec<String>,
) {
    // A free function rather than a closure: a closure capturing `errors`
    // holds it mutably for its whole lifetime and blocks every other push.
    fn expect(label: &str, want: Option<&String>, got: Option<&String>, errors: &mut Vec<String>) {
        let Some(want) = want else { return };
        match got {
            Some(got) if got == want => {}
            Some(got) => errors.push(format!("cohort.{label}: expected {want}, got {got}")),
            None => errors.push(format!("cohort.{label}: expected {want}, got nothing")),
        }
    }

    if let Some(want) = expected.concentration_present {
        let got = report.concentration.is_some();
        if got != want {
            errors.push(format!(
                "cohort.concentration_present: expected {want}, got {got}"
            ));
        }
    }
    if let Some(c) = &report.concentration {
        expect(
            "top_n_share",
            expected.top_n_share.as_ref(),
            Some(&c.top_n_share),
            errors,
        );
        expect("hhi", expected.hhi.as_ref(), Some(&c.hhi), errors);
        if let Some(want) = expected.recipients_to_half {
            if c.recipients_to_half != want {
                errors.push(format!(
                    "cohort.recipients_to_half: expected {want}, got {}",
                    c.recipients_to_half
                ));
            }
        }
    } else {
        for (label, want) in [
            ("top_n_share", expected.top_n_share.as_ref()),
            ("hhi", expected.hhi.as_ref()),
        ] {
            if want.is_some() {
                errors.push(format!("cohort.{label}: expected a value, got no section"));
            }
        }
    }

    if let Some(want) = expected.risk_present {
        let got = report.risk.is_some();
        if got != want {
            errors.push(format!("cohort.risk_present: expected {want}, got {got}"));
        }
    }
    if let Some(r) = &report.risk {
        if let Some(want) = expected.risk_measured {
            if r.measured != want {
                errors.push(format!(
                    "cohort.risk_measured: expected {want}, got {}",
                    r.measured
                ));
            }
        }
        if let Some(want) = expected.risk_thin {
            if r.thin != want {
                errors.push(format!("cohort.risk_thin: expected {want}, got {}", r.thin));
            }
        }
        expect(
            "thin_reward_share",
            expected.thin_reward_share.as_ref(),
            Some(&r.thin_reward_share),
            errors,
        );
        expect(
            "min_health_factor",
            expected.min_health_factor.as_ref(),
            r.min_health_factor.as_ref(),
            errors,
        );
    } else if expected.risk_measured.is_some() || expected.thin_reward_share.is_some() {
        errors.push("cohort.risk: expected values, got no section".to_string());
    }
}
