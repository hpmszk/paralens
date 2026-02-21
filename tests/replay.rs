//! Replay testing: run pipeline on fixture (or future: 10k blocks / 1M txs from mainnet).
//! Check: no crash, no hang, no invariant violation.

mod common;

use common::complex_realistic_tx_fixture;
use paralens::{run_with_primitives, validate_primitive_deltas};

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
