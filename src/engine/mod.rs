//! Deterministic value-flow engine (L0 boundary → L1 reconstruction → L2 transfers → L3 flow → L4 primitives).

mod boundary;
mod config;
mod flow;
mod hash;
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
pub use reconstruction::{AssetId, Movement, MovementOrigin, reconstruct_movements};
pub use transfer_graph::{TransferEdge, TransferGraph};
pub use transfers::{Transfer, movements_to_transfers};
pub use primitives::{detect_all, Primitive, PrimitiveKind, TransferRef};

/// Run the pipeline: RawTransaction -> movements, transfers, flow state.
pub fn run(raw: RawTransaction) -> (Vec<Movement>, Vec<Transfer>, FlowState) {
    let movements = reconstruct_movements(&raw);
    let transfers = movements_to_transfers(&movements, raw.hash);
    let flow = compute_flow_state(&transfers);
    (movements, transfers, flow)
}

/// Run the pipeline and Layer 4 primitive detection.
pub fn run_with_primitives(raw: RawTransaction) -> (Vec<Movement>, Vec<Transfer>, FlowState, Vec<Primitive>) {
    let (movements, transfers, flow) = run(raw);
    let primitives = detect_all(&flow, &transfers);
    (movements, transfers, flow, primitives)
}
