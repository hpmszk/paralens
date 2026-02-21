//! Mutation testing: take real/fixture transactions, mutate (amount, order, remove, duplicate), rerun classifier.
//! If output drastically breaks invariant → system is brittle.

mod common;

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
    transfers[0].amount = transfers[0].amount.saturating_add(alloy_primitives::U256::from(1u32));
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
    let mutated: Vec<_> = transfers.iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, t)| t.clone()).collect();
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
