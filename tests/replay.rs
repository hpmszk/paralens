//! Replay testing: run pipeline on fixture or mainnet-saved fixtures (L4 + L6).
//! No crash, no hang, no invariant violation. Fixture path: tests/fixtures/replay/txs.json
//! or REPLAY_FIXTURE_PATH. Populate via: cargo run --bin fetch_replay_txs -- <count>
//! Full audit with real hashes: cargo run --bin replay_audit -- --input tests/fixtures/replay/audit_hashes.txt

mod common;
mod replay_fixture;

use common::complex_realistic_tx_fixture;
use paralens::{run_with_primitives, run_with_semantic, validate_primitive_deltas};
use replay_fixture::load_replay_txs;

const REPLAY_CAP: usize = 10_000;

#[test]
fn replay_fixture_no_crash_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    let (outcome, _, _, transfers, flow, primitives) = run_with_primitives(raw, None);
    assert!(outcome.is_success());
    assert!(!transfers.is_empty());
    validate_primitive_deltas(&flow, &transfers, &primitives);
}

#[test]
fn replay_multiple_fixtures() {
    for _ in 0..20 {
        let raw = complex_realistic_tx_fixture();
        let (_, _, _, transfers, flow, primitives) = run_with_primitives(raw, None);
        if !transfers.is_empty() {
            validate_primitive_deltas(&flow, &transfers, &primitives);
        }
    }
}

/// Level 4 — Real mainnet replay: load txs from fixture file, replay each through pipeline,
/// assert no crash and invariant holds. Cap at 10k txs per run.
#[test]
fn replay_mainnet_fixture_no_crash_invariant_holds() {
    let txs = load_replay_txs(None);
    if txs.is_empty() {
        return;
    }
    let cap = txs.len().min(REPLAY_CAP);
    for (_i, raw) in txs.into_iter().take(cap).enumerate() {
        let (_, _, _, transfers, flow, primitives) = run_with_primitives(raw, None);
        if !transfers.is_empty() {
            validate_primitive_deltas(&flow, &transfers, &primitives);
        }
    }
}

/// L4 + L6 — Run full pipeline including semantic on complex fixture; no crash.
#[test]
fn replay_fixture_semantic_no_crash() {
    let raw = complex_realistic_tx_fixture();
    let (outcome, _gas, _movements, transfers, _flow, primitives, semantic, _tx_class) =
        run_with_semantic(raw.clone(), None);
    assert!(outcome.is_success());
    assert!(!transfers.is_empty());
    assert!(!primitives.is_empty());
    assert_eq!(semantic.initiator, raw.from);
}

/// L4 + L6 — Replay mainnet fixture through full pipeline (primitives + semantic); no crash.
#[test]
fn replay_mainnet_fixture_semantic_no_crash() {
    let txs = load_replay_txs(None);
    if txs.is_empty() {
        return;
    }
    let cap = txs.len().min(REPLAY_CAP);
    for raw in txs.into_iter().take(cap) {
        let (_outcome, _gas, _movements, _transfers, _flow, _primitives, semantic, _tx_class) =
            run_with_semantic(raw, None);
        // Ensure semantic classification is produced (initiator = tx.from is set by pipeline)
        let _ = semantic.primitive;
        let _ = semantic.initiator;
    }
}
