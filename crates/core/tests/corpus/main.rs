//! Transaction corpus — data-driven, hermetic regression suite.
//!
//! Each fixture lives in `tests/corpus/<category>/<id>/` and holds three files:
//!   - `tx.json`       — committed `RawTransaction` (L0 input)
//!   - `trace.json`    — committed `NormalizedCallFrame` (L0 input)
//!   - `expected.json` — the assertion spec (`Expected` below)
//!
//! The runner discovers every directory containing an `expected.json`, replays
//! it through the full L0→L6 pipeline via the offline [`FixtureProvider`] (no
//! RPC, no env vars), then asserts the expected fields **and** the global
//! invariants (`invariants::assert_global_invariants`).
//!
//! Adding coverage is a no-code operation: mint a fixture with
//! `cargo run --bin paralens -- --dump-fixture tests/corpus/<cat>/<id> <hash>`,
//! review the generated `expected.json`, commit. See `CLAUDE.md`.
//!
//! Run: `cargo test --test corpus -- --nocapture`

mod invariants;

use std::path::{Path, PathBuf};

use alloy_primitives::B256;
use paralens::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl, RegistrySnapshot};
use paralens::{ChainId, FixtureProvider};

/// Per-fixture assertion spec. All fields except `tx_hash`/`chain`/`intent_kind`
/// are optional so fixtures stay terse and resistant to benign refactors.
#[derive(serde::Deserialize)]
struct Expected {
    tx_hash: String,
    chain: String,
    #[allow(dead_code)]
    category: Option<String>,
    /// Expected `IntentKind` variant name (e.g. "AggregatedSwap").
    intent_kind: String,
    /// Motif kinds that must appear among the projected intent's primary motifs.
    primary_motifs: Option<Vec<String>>,
    /// When set, require the intent actor and/or tx signer to be (un)flagged.
    flagged_actor: Option<bool>,
    /// When set, require `actor != signer` (true) or `actor == signer` (false).
    actor_ne_signer: Option<bool>,
    /// When set, require a reverted Morpho liquidate() call to decode from calldata.
    reverted_morpho_liquidation: Option<bool>,
    /// When set, require at least one Morpho liquidation leg to carry bad debt.
    morpho_liquidation_bad_debt_present: Option<bool>,
    /// Net signed change to each position kind's **asset** side, in base units,
    /// keyed by `PositionKind` variant name (e.g. `"LendingPosition"`).
    position_asset_net: Option<std::collections::BTreeMap<String, String>>,
    /// Net signed change to each position kind's **debt** side, in base units.
    position_debt_net: Option<std::collections::BTreeMap<String, String>>,
    /// Venue the position was attributed to (e.g. a Morpho market id), hex.
    position_venue: Option<String>,
    /// Known-gap fixture: still run + assert invariants, but record (don't fail)
    /// classification mismatches so the gap is tracked, not lost.
    #[serde(default)]
    pending: bool,
    #[allow(dead_code)]
    notes: Option<String>,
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

/// `format!("{:?}")` of an enum value, truncated to the leading variant name
/// (drops any tuple/struct payload). Stable as long as variant names are.
fn variant_name<T: std::fmt::Debug>(value: &T) -> String {
    let dbg = format!("{value:?}");
    dbg.split(|c: char| c == '(' || c == '{' || c == ' ')
        .next()
        .unwrap_or(&dbg)
        .to_string()
}

/// Recursively find every directory under `root` that contains `expected.json`.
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
            price_snapshot: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{}: analysis failed: {e:#}", dir.display()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PositionSideWanted {
    Asset,
    Debt,
}

/// Net signed quantity across every position delta of `kind`, on one side.
///
/// Summed rather than listed per-delta so an expectation survives a refactor
/// that splits or merges deltas without changing the economics.
fn net_position_quantity(a: &TransactionAnalysis, kind: &str, side: PositionSideWanted) -> String {
    use alloy_primitives::I256;
    let mut total = I256::ZERO;
    for delta in &a.economic.position_deltas {
        if variant_name(&delta.key.kind) != kind {
            continue;
        }
        match side {
            PositionSideWanted::Asset => {
                for entry in &delta.asset_deltas {
                    total = total.saturating_add(entry.signed_quantity);
                }
            }
            PositionSideWanted::Debt => {
                for entry in &delta.debt_deltas {
                    total = total.saturating_add(entry.signed_quantity);
                }
            }
        }
    }
    total.to_string()
}

/// Collect the violations for one fixture's expectations. Returns the list of
/// human-readable mismatches (empty == pass).
fn check_expectations(a: &TransactionAnalysis, spec: &Expected) -> Vec<String> {
    let mut errs = Vec::new();
    let intent = &a.intent_composition.projected_intent;

    let got_intent = variant_name(&intent.kind);
    if got_intent != spec.intent_kind {
        errs.push(format!(
            "intent_kind: expected {}, got {}",
            spec.intent_kind, got_intent
        ));
    }

    if let Some(want) = &spec.primary_motifs {
        let primary_kinds: Vec<String> =
            a.l4.motifs
                .iter()
                .filter(|m| intent.primary_motifs.contains(&m.id))
                .map(|m| variant_name(&m.kind))
                .collect();
        for w in want {
            if !primary_kinds.contains(w) {
                errs.push(format!(
                    "primary_motifs: expected {w} among {primary_kinds:?}"
                ));
            }
        }
    }

    if let Some(want_flagged) = spec.flagged_actor {
        let actor_flagged = intent
            .actor
            .map(|a| paralens::registry::flagged::is_flagged(&format!("{a:#x}")))
            .unwrap_or(false);
        if actor_flagged != want_flagged {
            errs.push(format!(
                "flagged_actor: expected {want_flagged}, got {actor_flagged}"
            ));
        }
    }

    if let Some(want_ne) = spec.actor_ne_signer {
        // Signer = tx.from, carried on L1 evidence.
        let signer = a.evidence.tx.from;
        let ne = intent.actor.map(|act| act != signer).unwrap_or(false);
        if ne != want_ne {
            errs.push(format!("actor_ne_signer: expected {want_ne}, got {ne}"));
        }
    }

    if let Some(want) = &spec.position_asset_net {
        for (kind, expected) in want {
            let got = net_position_quantity(a, kind, PositionSideWanted::Asset);
            if got.as_str() != expected.as_str() {
                errs.push(format!(
                    "position_asset_net[{kind}]: expected {expected}, got {got}"
                ));
            }
        }
    }

    if let Some(want) = &spec.position_debt_net {
        for (kind, expected) in want {
            let got = net_position_quantity(a, kind, PositionSideWanted::Debt);
            if got.as_str() != expected.as_str() {
                errs.push(format!(
                    "position_debt_net[{kind}]: expected {expected}, got {got}"
                ));
            }
        }
    }

    if let Some(want) = &spec.position_venue {
        let got = a
            .economic
            .position_deltas
            .iter()
            .find_map(|delta| delta.venue)
            .map_or_else(|| "none".to_string(), |venue| format!("{venue:#x}"));
        if &got != want {
            errs.push(format!("position_venue: expected {want}, got {got}"));
        }
    }

    if let Some(want) = spec.reverted_morpho_liquidation {
        let got = a.reconstruction.reverted_morpho_liquidation.is_some();
        if got != want {
            errs.push(format!(
                "reverted_morpho_liquidation: expected {want}, got {got}"
            ));
        }
    }

    if let Some(want) = spec.morpho_liquidation_bad_debt_present {
        let legs = paralens::morpho::lending_legs(
            &a.l4.motifs,
            &a.morpho_actions,
            a.price_snapshot.as_ref(),
            a.evidence.tx.chain_id,
            None,
        );
        let got = legs.iter().any(|leg| leg.bad_debt.is_some());
        if got != want {
            errs.push(format!(
                "morpho_liquidation_bad_debt_present: expected {want}, got {got}"
            ));
        }
    }

    errs
}

/// Every report is sealed, verifies against its own hash, and an independent
/// second analysis of the same inputs reproduces that hash bit for bit.
///
/// This is what lets a customer re-derive a report and compare hashes instead
/// of trusting ours: any nondeterminism in L1–L6 (map iteration order, clock
/// reads, float formatting) breaks it here, on every fixture, before it ships.
async fn check_report_seal(
    dir: &Path,
    spec: &Expected,
    analysis: &TransactionAnalysis,
) -> Result<(), String> {
    use paralens::presentation::tx_report::tx_report;
    use paralens_verify::Sealed;

    let registry = ethereum_registry();
    let chain_id = chain_from_str(&spec.chain).as_u64();
    let report = tx_report(analysis, chain_id, &registry);
    let seal = report.seal.as_ref().ok_or("report carries no seal")?;
    if !seal.input_id.starts_with("blake3:") {
        return Err(format!("input id {:?} is not a content id", seal.input_id));
    }
    if report.verify_hash() != Ok(true) {
        return Err("report does not verify against its own hash".into());
    }
    let again = tx_report(&analyze_fixture(dir, spec).await, chain_id, &registry);
    if again.output_hash() != report.output_hash() {
        return Err(format!(
            "re-analysis is not reproducible: {} then {}",
            report.output_hash(),
            again.output_hash()
        ));
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn corpus_classifies_and_holds_invariants() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus");
    let fixtures = discover_fixtures(&root);

    if fixtures.is_empty() {
        eprintln!("corpus: no fixtures yet under {}", root.display());
        return;
    }

    let mut failures: Vec<String> = Vec::new();
    let mut pending_notes: Vec<String> = Vec::new();
    let mut passed = 0usize;

    for dir in &fixtures {
        let rel = dir.strip_prefix(&root).unwrap_or(dir).display().to_string();
        let spec: Expected = {
            let bytes = std::fs::read(dir.join("expected.json"))
                .unwrap_or_else(|e| panic!("{rel}: read expected.json: {e}"));
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|e| panic!("{rel}: parse expected.json: {e}"))
        };

        let analysis = analyze_fixture(dir, &spec).await;

        // Invariants are non-negotiable, even for pending fixtures.
        invariants::assert_global_invariants(&analysis, &rel);
        if let Err(error) = check_report_seal(dir, &spec, &analysis).await {
            failures.push(format!("[FAIL] {rel}:\n    seal: {error}"));
        }

        // `CORPUS_DUMP_POSITIONS=1` prints each fixture's position quantities,
        // which is how a new expectation gets written from verified output.
        if std::env::var("CORPUS_DUMP_POSITIONS").is_ok() {
            for delta in &analysis.economic.position_deltas {
                if delta.asset_deltas.is_empty() && delta.debt_deltas.is_empty() {
                    continue;
                }
                eprintln!(
                    "  {rel}: {} {:?} venue={} asset={:?} debt={:?}",
                    variant_name(&delta.key.kind),
                    delta.effect,
                    delta
                        .venue
                        .map_or_else(|| "none".to_string(), |v| format!("{v:#x}")),
                    delta
                        .asset_deltas
                        .iter()
                        .map(|d| d.signed_quantity.to_string())
                        .collect::<Vec<_>>(),
                    delta
                        .debt_deltas
                        .iter()
                        .map(|d| d.signed_quantity.to_string())
                        .collect::<Vec<_>>()
                );
            }
        }

        let errs = check_expectations(&analysis, &spec);
        if errs.is_empty() {
            passed += 1;
        } else if spec.pending {
            pending_notes.push(format!("[pending] {rel}:\n    {}", errs.join("\n    ")));
        } else {
            failures.push(format!("[FAIL] {rel}:\n    {}", errs.join("\n    ")));
        }
    }

    eprintln!(
        "corpus: {} fixtures, {passed} passed, {} pending, {} failed",
        fixtures.len(),
        pending_notes.len(),
        failures.len()
    );
    for note in &pending_notes {
        eprintln!("{note}");
    }

    assert!(
        failures.is_empty(),
        "corpus regressions:\n{}",
        failures.join("\n")
    );
}
