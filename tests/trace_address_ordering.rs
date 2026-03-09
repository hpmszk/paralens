//! Trace address adversarial ordering: ensure trace sorting is lexicographically correct and canonical.
//! Naive string or length-based compare would break determinism; we require element-by-element numeric compare.

mod common;
use common::*;

use std::cmp::Ordering;

use paralens::engine::{sort_traces_depth_first, RawTrace};
use paralens::run;
use rand::seq::SliceRandom;
use rand::SeedableRng;

/// Lexicographic numeric compare: element by element, then shorter prefix first if equal.
/// This is the canonical order the engine must use.
fn trace_addr_cmp(a: &[u32], b: &[u32]) -> Ordering {
    let n = a.len().min(b.len());
    for i in 0..n {
        match a[i].cmp(&b[i]) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

/// Expected canonical order for the adversarial set (excluding root [] which engine skips).
const CANONICAL_ORDER: &[&[u32]] = &[&[0], &[0, 0], &[0, 1], &[0, 2], &[0, 10], &[1], &[1, 0]];

#[test]
fn trace_address_canonical_sort_order() {
    let mut addrs: Vec<Vec<u32>> = vec![
        vec![],
        vec![0],
        vec![0, 0],
        vec![0, 10],
        vec![0, 2],
        vec![1],
        vec![1, 0],
        vec![0, 1],
    ];
    addrs.sort_by(|a, b| trace_addr_cmp(a.as_slice(), b.as_slice()));

    let expected: Vec<Vec<u32>> = [
        vec![],
        vec![0],
        vec![0, 0],
        vec![0, 1],
        vec![0, 2],
        vec![0, 10],
        vec![1],
        vec![1, 0],
    ]
    .into();
    assert_eq!(
        addrs, expected,
        "Canonical order: lexicographic numeric, shorter prefix first"
    );
}

#[test]
fn flow_hash_stable_under_adversarial_trace_address_shuffle() {
    let a = addr(1);
    let b = addr(2);
    let c = addr(3);
    let d = addr(4);

    let traces: Vec<RawTrace> = [
        (vec![0], a, b, 10u128),
        (vec![0, 0], b, c, 20),
        (vec![0, 1], a, c, 5),
        (vec![0, 2], c, d, 15),
        (vec![0, 10], a, d, 7),
        (vec![1], b, d, 30),
        (vec![1, 0], d, a, 12),
    ]
    .into_iter()
    .map(|(addr, from, to, value)| trace_call(from, to, value, addr))
    .collect();

    let raw = raw_tx(tx_hash(1), a, Some(b), 0, vec![], traces);
    let baseline = run(raw.clone(), None);
    let baseline_flow = baseline.4;
    let mut rng = rand::rngs::StdRng::seed_from_u64(3);

    for _ in 0..50 {
        let mut permuted = raw.clone();
        permuted.traces.shuffle(&mut rng);

        let (_, _, _, _, flow) = run(permuted, None);
        assert_eq!(
            baseline_flow.flow_hash, flow.flow_hash,
            "flow_hash must be stable regardless of input trace order"
        );
        assert!(
            flow.per_address_asset.len() == baseline_flow.per_address_asset.len(),
            "same number of flow entries"
        );
    }
}

#[test]
fn internal_trace_sort_matches_lexicographic_numeric() {
    let a = addr(1);
    let b = addr(2);

    let traces: Vec<RawTrace> = CANONICAL_ORDER
        .iter()
        .enumerate()
        .map(|(i, addr)| trace_call(a, b, (i + 1) as u128, addr.to_vec()))
        .collect();

    let mut reversed: Vec<RawTrace> = traces.iter().cloned().rev().collect();
    sort_traces_depth_first(&mut reversed);

    for (i, t) in reversed.iter().enumerate() {
        assert_eq!(
            t.trace_address.as_slice(),
            CANONICAL_ORDER[i],
            "sorted trace at {} must match canonical order",
            i
        );
    }
}
