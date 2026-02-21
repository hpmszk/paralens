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
pub use reconstruction::{AssetId, Movement, MovementOrigin, reconstruct_movements};
pub use transfer_graph::{TransferEdge, TransferGraph};
pub use transfers::{Transfer, movements_to_transfers};
pub use primitives::{detect_all, Primitive, PrimitiveKind, TransferRef};

const TX_STATUS_SUCCESS: u8 = 1;

/// Run the pipeline: RawTransaction -> outcome, movements, transfers, flow state.
/// Reverted txs produce empty movements/transfers/flow; outcome and gas_used are always set.
pub fn run(raw: RawTransaction) -> (ExecutionOutcome, Vec<Movement>, Vec<Transfer>, FlowState) {
    let outcome = if raw.status == TX_STATUS_SUCCESS {
        ExecutionOutcome::Success { gas_used: raw.gas_used }
    } else {
        ExecutionOutcome::Reverted { gas_used: raw.gas_used }
    };
    let movements = reconstruct_movements(&raw);
    let transfers = movements_to_transfers(&movements, raw.hash);
    let flow = compute_flow_state(&transfers);
    (outcome, movements, transfers, flow)
}

/// Run the pipeline and Layer 4 primitive detection.
pub fn run_with_primitives(raw: RawTransaction) -> (ExecutionOutcome, Vec<Movement>, Vec<Transfer>, FlowState, Vec<Primitive>) {
    let (outcome, movements, transfers, flow) = run(raw);
    let primitives = detect_all(&flow, &transfers);
    (outcome, movements, transfers, flow, primitives)
}
