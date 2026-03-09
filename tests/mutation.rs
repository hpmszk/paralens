//! Mutation testing: take real/fixture transactions, mutate (amount, order, remove, duplicate, raw log/trace), rerun.
//! Level 5: mutate at RawTransaction level (one log amount, one trace value); classification stability or invariant holds.

mod common;

use alloy_primitives::U256;
use common::complex_realistic_tx_fixture;
use paralens::engine::compute_flow_state;
use paralens::{detect_all, run_with_primitives, validate_primitive_deltas};

#[test]
fn mutation_increase_transfer_amount_by_one_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    let (_, _, _, mut transfers, _, _) = run_with_primitives(raw.clone(), None);
    if transfers.is_empty() {
        return;
    }
    // Mutate: increase first transfer amount by 1
    transfers[0].amount = transfers[0]
        .amount
        .saturating_add(alloy_primitives::U256::from(1u32));
    let flow = compute_flow_state(&transfers);
    let primitives = detect_all(&flow, &transfers, None);
    validate_primitive_deltas(&flow, &transfers, &primitives);
}

#[test]
fn mutation_remove_one_transfer_from_mid_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    let (_, _, _, transfers, _, _) = run_with_primitives(raw, None);
    if transfers.len() < 2 {
        return;
    }
    let mutated: Vec<_> = transfers
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 1)
        .map(|(_, t)| t.clone())
        .collect();
    let flow = compute_flow_state(&mutated);
    let primitives = detect_all(&flow, &mutated, None);
    validate_primitive_deltas(&flow, &mutated, &primitives);
}

#[test]
fn mutation_duplicate_transfer_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    let (_, _, _, transfers, _, _) = run_with_primitives(raw, None);
    if transfers.is_empty() {
        return;
    }
    let mut duplicated = transfers.clone();
    let t0 = transfers[0].clone();
    duplicated.insert(1, t0);
    let flow = compute_flow_state(&duplicated);
    let primitives = detect_all(&flow, &duplicated, None);
    validate_primitive_deltas(&flow, &duplicated, &primitives);
}

#[test]
fn mutation_reorder_transfers_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    let (_, _, _, mut transfers, _, _) = run_with_primitives(raw, None);
    if transfers.len() < 2 {
        return;
    }
    transfers.swap(0, 1);
    let flow = compute_flow_state(&transfers);
    let primitives = detect_all(&flow, &transfers, None);
    validate_primitive_deltas(&flow, &transfers, &primitives);
}

/// Level 5 — Mutate raw tx: change one log amount, rerun full pipeline, invariant must hold.
#[test]
fn mutation_mutate_one_log_amount_raw_tx_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    if raw.logs.is_empty() {
        return;
    }
    let mut mutated = raw.clone();
    let idx = 0;
    if mutated.logs[idx].data.len() >= 32 {
        let mut amount = U256::from_be_slice(&mutated.logs[idx].data[0..32]);
        amount = amount.saturating_add(U256::from(1u32));
        mutated.logs[idx].data = amount.to_be_bytes::<32>().to_vec();
    }
    let (_, _, _, transfers, flow, primitives) = run_with_primitives(mutated, None);
    if !transfers.is_empty() {
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}

/// Level 5 — Mutate raw tx: change one trace value, rerun full pipeline, invariant must hold.
#[test]
fn mutation_mutate_one_trace_value_raw_tx_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    if raw.traces.is_empty() {
        return;
    }
    let mut mutated = raw.clone();
    mutated.traces[0].value = mutated.traces[0].value.saturating_add(U256::from(1u32));
    let (_, _, _, transfers, flow, primitives) = run_with_primitives(mutated, None);
    if !transfers.is_empty() {
        validate_primitive_deltas(&flow, &transfers, &primitives);
    }
}

/// Level 5 — Classification stability: original and mutated (log amount +1) both satisfy invariant.
/// Classification may change (e.g. different primitive count); we only require no crash and invariant.
#[test]
fn mutation_classification_stability_or_invariant_holds() {
    let raw = complex_realistic_tx_fixture();
    let (_, _, _, transfers_orig, flow_orig, prims_orig) = run_with_primitives(raw.clone(), None);
    if !transfers_orig.is_empty() {
        validate_primitive_deltas(&flow_orig, &transfers_orig, &prims_orig);
    }
    let mut mutated = raw;
    if !mutated.logs.is_empty() && mutated.logs[0].data.len() >= 32 {
        let mut amount = U256::from_be_slice(&mutated.logs[0].data[0..32]);
        amount = amount.saturating_add(U256::from(1u32));
        mutated.logs[0].data = amount.to_be_bytes::<32>().to_vec();
    }
    let (_, _, _, transfers_mut, flow_mut, prims_mut) = run_with_primitives(mutated, None);
    if !transfers_mut.is_empty() {
        validate_primitive_deltas(&flow_mut, &transfers_mut, &prims_mut);
    }
}
