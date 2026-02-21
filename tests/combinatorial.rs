//! Combinatorial primitive mixing: random combinations of Mint, Burn, Exchange, RoundTrip,
//! and nested transfers in one transaction. Run classifier and verify total_delta == sum(primitive_delta).

mod common;

use common::generators::generate_random_tx_pattern;
use paralens::engine::compute_flow_state;
use paralens::{detect_all, validate_primitive_deltas, FlowState, Primitive, Transfer};

fn default_tx_hash() -> [u8; 32] {
    let mut h = [0u8; 32];
    h[0] = 42;
    h[31] = 42;
    h
}

fn run_classifier(transfers: &[Transfer]) -> (FlowState, Vec<Primitive>) {
    let flow = compute_flow_state(transfers);
    let primitives = detect_all(&flow, transfers, None);
    (flow, primitives)
}

#[test]
fn combinatorial_random_mix_invariant_total_delta_equals_primitive_delta() {
    let tx_hash = default_tx_hash();
    for seed in 0..50 {
        let transfers = generate_random_tx_pattern(seed, tx_hash, 64);
        if transfers.is_empty() {
            continue;
        }
        let (flow, primitives) = run_classifier(&transfers);
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}

#[test]
fn combinatorial_heavy_mix() {
    let tx_hash = default_tx_hash();
    let transfers = generate_random_tx_pattern(0x1234, tx_hash, 128);
    assert!(!transfers.is_empty());
    let (flow, primitives) = run_classifier(&transfers);
    validate_primitive_deltas(&flow, &transfers, &primitives);
}
