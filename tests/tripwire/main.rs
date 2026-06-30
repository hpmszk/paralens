//! Tripwire risk-engine regression suite — the false-positive gate.
//!
//! This replays **every committed corpus fixture** (real Ethereum transactions,
//! offline via [`FixtureProvider`]) through the Tripwire risk engine from the
//! perspective of each transaction's economic subject, and asserts that the
//! high-precision **alert channel stays silent** on all of them.
//!
//! That is the operational meaning of "no false positives": across a growing
//! corpus of real, overwhelmingly-benign transactions (swaps, liquidity, MEV,
//! transfers, …), the engine must not page anyone. A fixture that *should*
//! legitimately alert is opted in explicitly via [`EXPECTED_ALERTS`]; everything
//! else must be clean. The complementary positive direction (each rule fires when
//! its danger pattern truly holds) is proven by the unit tests in
//! `src/tripwire/risk.rs`.
//!
//! Offline note: fixtures are analyzed without a price RPC, so USD valuation is
//! unavailable and the dollar-grounded `NetValueExit` rule is *withheld* by
//! design. The structural rules (drain shape, dangerous approval, flagged
//! counterparty) are fully exercised — they are exactly the ones that must never
//! misfire on a benign transaction.
//!
//! Run: `cargo test --test tripwire -- --nocapture`

use std::path::{Path, PathBuf};

use alloy_primitives::{Address, B256};
use paralens::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl, RegistrySnapshot};
use paralens::tripwire::{assess, risk_input_from_analysis, NoOracle, WatchConfig};
use paralens::{ChainId, FixtureProvider};

/// Fixtures (by path relative to `tests/corpus/`) that are *expected* to raise at
/// least one alert from their subject's perspective — deliberate danger cases.
/// Empty today: the standing corpus is benign. Add an entry when a malicious
/// fixture is minted, so the FP gate doesn't flag it as a regression.
const EXPECTED_ALERTS: &[&str] = &[];

#[derive(serde::Deserialize)]
struct Expected {
    tx_hash: String,
    chain: String,
}

fn empty_registry() -> RegistryResolverImpl {
    RegistryResolverImpl::new(RegistrySnapshot {
        id: String::new(),
        built_at_block: 0,
        contracts: Vec::new(),
        events: Vec::new(),
        selectors: Vec::new(),
        capabilities: Vec::new(),
        asset_relations: Vec::new(),
        factories: Vec::new(),
        bridges: Vec::new(),
        aa_entrypoints: Vec::new(),
        fingerprints: Vec::new(),
    })
}

fn ethereum_registry() -> RegistryResolverImpl {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    match load_registry_from_yaml(&path) {
        Ok(snapshot) => RegistryResolverImpl::new(snapshot),
        Err(_) => empty_registry(),
    }
}

fn chain_from_str(s: &str) -> ChainId {
    match s.trim().to_ascii_lowercase().as_str() {
        "ethereum" | "eth" | "mainnet" | "1" => ChainId::Ethereum,
        "base" | "8453" => ChainId::Base,
        "arbitrum" | "42161" => ChainId::Arbitrum,
        "optimism" | "10" => ChainId::Optimism,
        "polygon" | "137" => ChainId::Polygon,
        other => panic!("unknown chain in fixture: {other}"),
    }
}

fn discover_fixtures(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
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
            } else if path.file_name().and_then(|n| n.to_str()) == Some("expected.json") {
                has_expected = true;
            }
        }
        if has_expected {
            out.push(dir);
        }
    }
    out.sort();
    out
}

async fn analyze_fixture(dir: &Path, spec: &Expected) -> TransactionAnalysis {
    let tx_hash: B256 = spec
        .tx_hash
        .parse()
        .unwrap_or_else(|e| panic!("{}: bad tx_hash: {e}", dir.display()));
    let chain = chain_from_str(&spec.chain);
    let provider = FixtureProvider::new(dir.to_path_buf(), chain);
    let registry = ethereum_registry();

    analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id: chain,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{}: analysis failed: {e:#}", dir.display()))
}

/// The wallet to assess from: the elected economic subject, falling back to the
/// transaction signer. This is the address a watchlist would most naturally hold.
fn watched_subject(a: &TransactionAnalysis) -> Address {
    a.economic.subject.unwrap_or(a.evidence.tx.from)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn risk_engine_no_false_positives_on_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus");
    let fixtures = discover_fixtures(&root);

    if fixtures.is_empty() {
        eprintln!("tripwire: no corpus fixtures yet under {}", root.display());
        return;
    }

    let config = WatchConfig::default();
    let oracle = NoOracle;

    let mut unexpected_alerts: Vec<String> = Vec::new();
    let mut missing_alerts: Vec<String> = Vec::new();
    let mut clean = 0usize;
    let mut alerted = 0usize;

    for dir in &fixtures {
        let rel = dir.strip_prefix(&root).unwrap_or(dir).display().to_string();
        let spec: Expected = {
            let bytes = std::fs::read(dir.join("expected.json"))
                .unwrap_or_else(|e| panic!("{rel}: read expected.json: {e}"));
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|e| panic!("{rel}: parse expected.json: {e}"))
        };

        let analysis = analyze_fixture(dir, &spec).await;
        let watched = watched_subject(&analysis);
        let input = risk_input_from_analysis(&analysis, watched, &oracle);
        let assessment = assess(&input, &config);

        let expects_alert = EXPECTED_ALERTS.contains(&rel.as_str());
        match (assessment.is_clean(), expects_alert) {
            (true, false) => clean += 1,
            (false, true) => alerted += 1,
            (false, false) => {
                // A benign fixture tripped the alert channel — a false positive.
                let rules: Vec<&str> = assessment.alerts.iter().map(|a| a.rule.as_str()).collect();
                let reasons: Vec<String> =
                    assessment.alerts.iter().map(|a| a.reason.clone()).collect();
                unexpected_alerts.push(format!(
                    "[FALSE POSITIVE] {rel} (watched {watched:#x}) fired {rules:?}\n    {}",
                    reasons.join("\n    ")
                ));
            }
            (true, true) => {
                missing_alerts.push(format!(
                    "[MISSED] {rel} was expected to alert but stayed clean"
                ));
            }
        }
    }

    eprintln!(
        "tripwire: {} fixtures, {clean} clean, {alerted} alerted-as-expected, \
         {} false positives, {} missed",
        fixtures.len(),
        unexpected_alerts.len(),
        missing_alerts.len()
    );

    let mut problems = unexpected_alerts;
    problems.extend(missing_alerts);
    assert!(
        problems.is_empty(),
        "risk-engine regressions:\n{}",
        problems.join("\n")
    );
}
