//! Deterministic value-flow engine (L0 boundary → L1 reconstruction → L2 transfers → L3 flow → L4 primitives).

mod boundary;
mod config;
mod flow;
mod hash;
mod outcome;
mod reconstruction;
mod transfer_graph;
mod transfers;
mod primitives;

#[cfg(test)]
mod engine_tests;

pub use config::EngineConfig;
pub use boundary::{
    RawLog, RawTrace, RawTransaction, BoundaryError, raw_transaction_from_hypersync,
    sort_logs_by_index, sort_traces_depth_first,
};
pub use flow::{FlowEntry, FlowState, compute_flow_state};
pub use hash::{keccak256, movement_id};
pub use outcome::ExecutionOutcome;
pub use reconstruction::{
    reconstruct_movements, reconstruct_movements_attempted, gas_burn_movement,
    AssetId, Movement, MovementOrigin,
};
pub use transfer_graph::{TransferEdge, TransferGraph};
pub use transfers::{Transfer, movements_to_transfers};
pub use primitives::{detect_all, Primitive, PrimitiveKind, TransferRef};

const TX_STATUS_SUCCESS: u8 = 1;

/// Run the pipeline: RawTransaction -> outcome, movements, transfers, flow state.
/// Reverted txs produce empty movements/transfers/flow; outcome and gas_used are always set.
/// When `config` is provided: gas_payer overrides tx.from for gas burn; gas burn is added
/// when effective_gas_price and gas_used are non-zero.
pub fn run(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (ExecutionOutcome, Vec<Movement>, Vec<Transfer>, FlowState) {
    let outcome = if raw.status == TX_STATUS_SUCCESS {
        ExecutionOutcome::Success { gas_used: raw.gas_used }
    } else {
        ExecutionOutcome::Reverted { gas_used: raw.gas_used }
    };
    let mut movements = reconstruct_movements(&raw);
    let gas_payer = config
        .and_then(|c| c.gas_payer)
        .unwrap_or(raw.from);
    if let Some(gas_mov) = reconstruction::gas_burn_movement(&raw, gas_payer, movements.len() as u32) {
        movements.push(gas_mov);
    }
    let transfers = movements_to_transfers(&movements, raw.hash);
    let flow = compute_flow_state(&transfers);
    (outcome, movements, transfers, flow)
}

/// Run the pipeline and Layer 4 primitive detection.
/// Primitives are computed per connected component (TransferGraph), then merged.
/// When `config.external_boundary` is set, primitives get `involved_external_addresses`.
pub fn run_with_primitives(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (ExecutionOutcome, Vec<Movement>, Vec<Transfer>, FlowState, Vec<Primitive>) {
    let (outcome, movements, transfers, flow) = run(raw, config);
    let graph = TransferGraph::build_from_transfers(&transfers);
    let components = graph.connected_components();
    let mut all_primitives = Vec::new();
    for component in components {
        let subset: Vec<Transfer> = component
            .iter()
            .map(|&i| transfers[i].clone())
            .collect();
        let mut prims = detect_all(&flow, &subset, config);
        for p in &mut prims {
            for r in &mut p.transfer_refs {
                r.0 = component[r.0];
            }
        }
        all_primitives.extend(prims);
    }
    all_primitives.sort_by_cached_key(|p| p.execution_order.unwrap_or(u32::MAX));
    (outcome, movements, transfers, flow, all_primitives)
}
