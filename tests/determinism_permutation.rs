//! Input permutation fuzzing: prove flow_hash(raw_tx) is independent of input ordering.
//! RPC providers do not guarantee stable trace or log ordering; the engine must be ordering-independent.

mod common;
use common::*;

use paralens::{run, FlowState, RawTransaction};
use rand::seq::SliceRandom;
use rand::SeedableRng;

fn run_pipeline(raw: &RawTransaction) -> FlowState {
    let (_, _, _, _, flow) = run(raw.clone(), None);
    flow
}

fn flow_state_eq(a: &FlowState, b: &FlowState) -> bool {
    if a.flow_hash != b.flow_hash {
        return false;
    }
    if a.per_address_asset.len() != b.per_address_asset.len() {
        return false;
    }
    for (k, va) in &a.per_address_asset {
        match b.per_address_asset.get(k) {
            Some(vb) => {
                if va.gross_in != vb.gross_in || va.gross_out != vb.gross_out || va.net != vb.net {
                    return false;
                }
            }
            None => return false,
        }
    }
    true
}

#[test]
fn flow_hash_is_ordering_independent() {
    let raw = complex_realistic_tx_fixture();
    let baseline = run_pipeline(&raw);
    let mut rng = rand::rngs::StdRng::seed_from_u64(0);

    for _ in 0..100 {
        let mut permuted = raw.clone();
        permuted.logs.shuffle(&mut rng);
        permuted.traces.shuffle(&mut rng);

        let result = run_pipeline(&permuted);

        assert_eq!(
            baseline.flow_hash, result.flow_hash,
            "flow_hash must be identical regardless of log/trace order"
        );
        assert!(
            flow_state_eq(&baseline, &result),
            "per_address_asset and flow_hash must match"
        );
    }
}

#[test]
fn flow_hash_independent_shuffle_logs_only() {
    let raw = complex_realistic_tx_fixture();
    let baseline = run_pipeline(&raw);
    let mut rng = rand::rngs::StdRng::seed_from_u64(1);

    for _ in 0..50 {
        let mut permuted = raw.clone();
        permuted.logs.shuffle(&mut rng);

        let result = run_pipeline(&permuted);
        assert_eq!(baseline.flow_hash, result.flow_hash);
        assert!(flow_state_eq(&baseline, &result));
    }
}

#[test]
fn flow_hash_independent_shuffle_traces_only() {
    let raw = complex_realistic_tx_fixture();
    let baseline = run_pipeline(&raw);
    let mut rng = rand::rngs::StdRng::seed_from_u64(2);

    for _ in 0..50 {
        let mut permuted = raw.clone();
        permuted.traces.shuffle(&mut rng);

        let result = run_pipeline(&permuted);
        assert_eq!(baseline.flow_hash, result.flow_hash);
        assert!(flow_state_eq(&baseline, &result));
    }
}

#[test]
fn flow_hash_independent_reverse_order() {
    let raw = complex_realistic_tx_fixture();
    let baseline = run_pipeline(&raw);

    let mut rev_logs = raw.clone();
    rev_logs.logs.reverse();
    assert!(flow_state_eq(&baseline, &run_pipeline(&rev_logs)));
    assert_eq!(baseline.flow_hash, run_pipeline(&rev_logs).flow_hash);

    let mut rev_traces = raw.clone();
    rev_traces.traces.reverse();
    assert!(flow_state_eq(&baseline, &run_pipeline(&rev_traces)));
    assert_eq!(baseline.flow_hash, run_pipeline(&rev_traces).flow_hash);
}

#[test]
fn flow_hash_independent_rotate() {
    let raw = complex_realistic_tx_fixture();
    let baseline = run_pipeline(&raw);

    for k in 1..raw.logs.len() {
        let mut rotated = raw.clone();
        rotated.logs.rotate_left(k);
        let result = run_pipeline(&rotated);
        assert_eq!(baseline.flow_hash, result.flow_hash, "rotate logs by {}", k);
        assert!(flow_state_eq(&baseline, &result));
    }

    for k in 1..raw.traces.len() {
        let mut rotated = raw.clone();
        rotated.traces.rotate_left(k);
        let result = run_pipeline(&rotated);
        assert_eq!(
            baseline.flow_hash, result.flow_hash,
            "rotate traces by {}",
            k
        );
        assert!(flow_state_eq(&baseline, &result));
    }
}

#[test]
fn flow_hash_unchanged_with_noop_zero_value_logs_interleaved() {
    let raw = complex_realistic_tx_fixture();
    let baseline = run_pipeline(&raw);

    let token_noise = addr(0xff);
    let noop1 = erc20_log_zero(token_noise, addr(1), addr(2), 100);
    let noop2 = erc20_log_zero(token_noise, addr(3), addr(4), 101);

    let mut with_noise = raw.clone();
    with_noise.logs.push(noop1.clone());
    with_noise.logs.push(noop2.clone());

    let result = run_pipeline(&with_noise);
    assert_eq!(
        baseline.flow_hash, result.flow_hash,
        "Inserting zero-value (no-op) logs must not change flow_hash"
    );
    assert!(flow_state_eq(&baseline, &result));
}
