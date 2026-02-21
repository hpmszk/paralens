//! Chaos testing: generate many random transfers, classify, assert no panic and invariant.
//! Run with: cargo test --test chaos chaos_1k_random_transfers

mod common;

use common::generators::{random_transfer, generate_random_tx_pattern};
use paralens::engine::compute_flow_state;
use paralens::{detect_all, validate_primitive_deltas};
use rand::rngs::StdRng;
use rand::Rng;
use rand::SeedableRng;

fn default_tx_hash() -> [u8; 32] {
    let mut h = [0u8; 32];
    h[0] = 42;
    h[31] = 42;
    h
}

#[test]
fn chaos_1k_random_transfers() {
    let tx_hash = default_tx_hash();
    let mut rng = StdRng::seed_from_u64(0x1234);
    let mut transfers = Vec::with_capacity(1000);
    for i in 0..1000u32 {
        transfers.push(random_transfer(&mut rng, tx_hash, i));
    }
    let flow = compute_flow_state(&transfers);
    let primitives = detect_all(&flow, &transfers, None);
    validate_primitive_deltas(&flow, &transfers, &primitives);
}

#[test]
fn chaos_many_combinatorial_patterns() {
    let tx_hash = default_tx_hash();
    for seed in 0..200 {
        let transfers = generate_random_tx_pattern(seed, tx_hash, 128);
        if transfers.len() < 2 {
            continue;
        }
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}

/// Level 6 — Chaos at scale: 1M random transfer sets (or CHAOS_ITERATIONS env). Run with:
///   cargo test --release --test chaos -- --ignored chaos_scale_1m
///   CHAOS_ITERATIONS=100000 cargo test --release --test chaos -- --ignored chaos_scale_1m
#[test]
#[ignore]
fn chaos_scale_1m() {
    let iters = std::env::var("CHAOS_ITERATIONS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_000_000);
    let tx_hash = default_tx_hash();
    let mut rng = StdRng::seed_from_u64(0xabcd);
    for _ in 0..iters {
        let n = rng.gen_range(1..=50);
        let mut transfers = Vec::with_capacity(n as usize);
        for i in 0..n {
            transfers.push(random_transfer(&mut rng, tx_hash, i));
        }
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}
