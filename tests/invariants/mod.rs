//! Layer 4 invariant test suite.
//!
//! Pipeline per test: load/simulate tx → compute transfers → compute Δ(balance) → run classifier
//! → validate primitives cover 100% of Δ, expected kinds, no leftover.

mod bridge;
mod burn;
mod flashloan;
mod layer5_strategy;
mod layer6_semantic;
mod liquidation;
mod mint;
mod multi_hop;
mod staking;
mod swap;

use alloy_primitives::{Address, I256, U256};
use paralens::detect_all;
use paralens::engine::{
    compute_flow_state, movement_id_synthetic, run_with_primitives, validate_primitive_deltas,
    AssetId,
    FlowState, Primitive, RawTransaction, Transfer,
};

// ---------- Shared helpers ----------

pub(crate) fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}

pub(crate) fn transfer(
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
        amount: U256::from(amount),
        execution_index: ix,
        call_depth: 0,
        log_index: None,
        trace_raw_index: None,
        movement_source: paralens::engine::MovementSource::Trace,
        host_trace_depth: 0,
        execution_caller: alloy_primitives::Address::ZERO,
        origin_trace: vec![],
        origin_uncertain: false,
    }
}

pub(crate) fn default_tx_hash() -> [u8; 32] {
    let mut h = [0u8; 32];
    h[0] = 42;
    h[31] = 42;
    h
}

/// Build flow and run classifier on transfers (no raw tx). Used for simulated scenarios.
pub(crate) fn flow_and_primitives(transfers: &[Transfer]) -> (FlowState, Vec<Primitive>) {
    let flow = compute_flow_state(transfers);
    let primitives = detect_all(&flow, transfers, None);
    (flow, primitives)
}

/// Run full pipeline from raw tx; return flow, transfers, primitives.
pub(crate) fn run_pipeline_with_primitives(
    raw: RawTransaction,
) -> (FlowState, Vec<Transfer>, Vec<Primitive>) {
    let (_, _, _, transfers, flow, primitives) = run_with_primitives(raw, None);
    (flow, transfers, primitives)
}

/// Assert sum(all primitive deltas) == flow (original Δ). No missing/double-counted transfers.
pub(crate) fn assert_primitive_deltas_match_flow(
    flow: &FlowState,
    transfers: &[Transfer],
    primitives: &[Primitive],
) {
    validate_primitive_deltas(flow, transfers, primitives);
}

/// Sum net delta for (address, asset) from flow.
pub(crate) fn net_delta(flow: &FlowState, addr: Address, asset: AssetId) -> I256 {
    flow.per_address_asset
        .get(&(addr, asset))
        .map(|e| e.net)
        .unwrap_or(I256::ZERO)
}

// ---------- Global invariant meta-test ----------

/// Global invariant: sum(all primitive deltas) == original transaction delta.
/// Guarantees no missing transfers, no double counting, no hidden state.
#[test]
fn global_invariant_primitive_deltas_equal_tx_delta() {
    use crate::common::{erc20_log, raw_tx, trace_call, tx_hash};

    let token_a = addr(0xaa);
    let token_b = addr(0xbb);
    let a = addr(1);
    let pool = addr(10);

    let logs = vec![
        erc20_log(token_a, a, pool, 100, 0),
        erc20_log(token_b, pool, a, 200, 1),
    ];
    let traces = vec![trace_call(a, pool, 0, vec![0])];
    let raw = raw_tx(tx_hash(1), a, Some(pool), 0, logs, traces);

    let (flow, transfers, primitives) = run_pipeline_with_primitives(raw);
    assert!(!transfers.is_empty(), "must have transfers");
    assert!(!primitives.is_empty(), "must have primitives");
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn global_invariant_mint_burn_flow_covered() {
    let zero = Address::ZERO;
    let token = addr(0xaa);
    let a = addr(1);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, zero, a, AssetId::Erc20(token), 1000, &h),
        transfer(1, a, zero, AssetId::Erc20(token), 100, &h),
    ];
    let (flow, primitives) = flow_and_primitives(&transfers);
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
