//! Shared helpers for adversarial tests: build transfers, run classifier, assert invariant.

use alloy_primitives::Address;
use paralens::engine::{
    compute_flow_state, movement_id_synthetic, AssetId, FlowState, MovementSource, Primitive, Transfer,
};
use paralens::{detect_all, validate_primitive_deltas};

pub fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}

pub fn transfer(
    ix: u32,
    from: Address,
    to: Address,
    asset: AssetId,
    amount: u128,
    tx_hash: &[u8; 32],
) -> Transfer {
    Transfer {
        transfer_id: movement_id_synthetic(tx_hash, ix),
        from,
        to,
        asset,
        amount: alloy_primitives::U256::from(amount),
        execution_index: ix,
        call_depth: 0,
        log_index: None,
        trace_raw_index: None,
        movement_source: MovementSource::Trace,
        host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
    }
}

pub fn tx_hash(seed: u8) -> [u8; 32] {
    let mut h = [0u8; 32];
    h[0] = seed;
    h[31] = seed;
    h
}

pub fn flow_and_primitives(transfers: &[Transfer]) -> (FlowState, Vec<Primitive>) {
    let flow = compute_flow_state(transfers);
    let primitives = detect_all(&flow, transfers, None);
    (flow, primitives)
}

pub fn assert_total_delta_equals_primitive_delta(
    flow: &FlowState,
    transfers: &[Transfer],
    primitives: &[Primitive],
) {
    validate_primitive_deltas(flow, transfers, primitives);
}
