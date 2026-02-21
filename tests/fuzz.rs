//! Fuzz testing: proptest strategy generates random transfers; run classifier; assert invariant.

mod common;

use common::generators::generate_random_tx_pattern;
use paralens::engine::compute_flow_state;
use paralens::{detect_all, validate_primitive_deltas};
use proptest::prelude::*;

fn default_tx_hash() -> [u8; 32] {
    let mut h = [0u8; 32];
    h[0] = 42;
    h[31] = 42;
    h
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    #[test]
    fn fuzz_random_pattern_invariant(seed: u64) {
        let tx_hash = default_tx_hash();
        let transfers = generate_random_tx_pattern(seed, tx_hash, 64);
        if transfers.is_empty() {
            return Ok(());
        }
        let flow = compute_flow_state(&transfers);
        let primitives = detect_all(&flow, &transfers, None);
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}
