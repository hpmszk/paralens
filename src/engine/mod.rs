//! Deterministic value-flow engine (L0 boundary → L1 reconstruction → L2 transfers → L3 flow → L4 primitives).

mod asset_sort;
mod boundary;
mod canonicalization;
mod config;
mod execution_timeline;
mod flow;
mod gas_accounting;
mod hash;
mod outcome;
mod primitives;
mod reconstruction;
mod transfer_graph;
mod transfers;
mod wrapped_parity;
mod heuristic;
mod execution_cluster;
mod causal_pipeline;
#[cfg(test)]
mod engine_tests;

pub use boundary::{
    raw_transaction_from_hypersync, sort_logs_by_index, sort_traces_depth_first, BoundaryError,
    RawBlockMeta, RawLog, RawTrace, RawTransaction,
};
pub use canonicalization::{
    canonicalize_movements, canonicalize_primitives, canonicalize_semantic_inputs,
    canonicalize_transfers,
};
pub use config::EngineConfig;
pub use flow::{compute_flow_state, FlowEntry, FlowState};
pub use gas_accounting::GasAccounting;
pub use hash::{keccak256, movement_id, movement_id_synthetic, MOVEMENT_ID_ABSENT};
pub use outcome::ExecutionOutcome;
pub use primitives::{
    classification_hash, detect_all, validate_primitive_deltas, Primitive, PrimitiveKind,
    TransferRef,
};
pub use asset_sort::AssetSortKey;
pub use reconstruction::{
    reconstruct_movements, reconstruct_movements_attributed, reconstruct_movements_attempted,
    AssetId, Movement, MovementOrigin, MovementSource,
};
pub use transfer_graph::{ExecutionGraphMetadata, TransferGraph};
pub use transfers::{movements_to_transfers, Transfer};
pub use causal_pipeline::{
    attach_transfer_to_frame, build_causal_edges, build_execution_tree, clusters_from_causal_edges,
    run_causal_pipeline, are_sibling_frames, is_prefix, prune_traces_v3, traces_execution_related,
    AttachmentMatchKind, CausalEdge, CausalPipelineReport, ExecutionTree, ExecutionTreeNode,
    NormalizedCallType, NormalizedTransferView, TransferAttachment, CAUSAL_GRAPH_MAX_TRANSFERS,
};
pub use wrapped_parity::{
    WrappedMapping, MAINNET_USDC, MAINNET_WETH, WRAPPED_PARITY,
};

// use crate::engine::execution_cluster::build_cluster;

const TX_STATUS_SUCCESS: u8 = 1;

/// L0–L3 from precomputed [`Movement`]s (e.g. truth-path or tests). Applies the same
/// canonicalization and transfer derivation as [`run`].
pub fn run_from_movements(
    raw: RawTransaction,
    movements: Vec<Movement>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
) {
    let outcome = if raw.status == TX_STATUS_SUCCESS {
        ExecutionOutcome::Success {
            gas_used: raw.gas_used,
        }
    } else {
        ExecutionOutcome::Reverted {
            gas_used: raw.gas_used,
        }
    };
    let gas = GasAccounting::from_tx(raw.gas_used, raw.effective_gas_price, raw.base_fee);
    let movements = canonicalize_movements(movements);
    let transfers = canonicalize_transfers(movements_to_transfers(&movements, raw.hash));
    let flow = compute_flow_state(&transfers);
    (outcome, gas, movements, transfers, flow)
}

/// Run the pipeline: RawTransaction -> outcome, gas (metadata), movements, transfers, flow state.
/// Gas is never part of L3 flow or primitives; it is metadata only (GasAccounting).
/// Reverted txs produce empty movements/transfers/flow; outcome and gas are always set.
pub fn run(
    raw: RawTransaction,
    _config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
) {
    let movements = reconstruct_movements(&raw);
    run_from_movements(raw, movements)
}

/// Same as [`run`], plus V3 L1–L4 causal pipeline output (normalized view, execution tree, edges, clusters).
pub fn run_with_causal_pipeline(
    raw: RawTransaction,
    _config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    CausalPipelineReport,
) {
    let outcome = if raw.status == TX_STATUS_SUCCESS {
        ExecutionOutcome::Success {
            gas_used: raw.gas_used,
        }
    } else {
        ExecutionOutcome::Reverted {
            gas_used: raw.gas_used,
        }
    };
    let gas = GasAccounting::from_tx(raw.gas_used, raw.effective_gas_price, raw.base_fee);
    let movements = canonicalize_movements(reconstruct_movements(&raw));
    let transfers = canonicalize_transfers(movements_to_transfers(&movements, raw.hash));
    let flow = compute_flow_state(&transfers);
    let report = causal_pipeline::run_causal_pipeline(&raw, &transfers);
    (outcome, gas, movements, transfers, flow, report)
}

/// Layer 4+ on top of a custom movement list (e.g. attributed truth-path); same as
/// [`run_with_primitives`] but movements are passed in.
pub fn run_with_primitives_from_movements(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
    movements: Vec<Movement>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
) {
    let (outcome, gas, movements, transfers, flow) = run_from_movements(raw, movements);
    crate::engine::execution_cluster::build_clusters::<Transfer>(&transfers);
    let graph = TransferGraph::build_from_transfers(&transfers);
    let components = graph.connected_components();
    let mut all_primitives = Vec::new();
    for component in components {
        let subset: Vec<Transfer> = component.iter().map(|&i| transfers[i].clone()).collect();
        let mut prims = detect_all(&flow, &subset, config);
        prims = primitives::merge_exchange_paths(&flow, prims);
        for p in &mut prims {
            for r in &mut p.transfer_refs {
                r.0 = component[r.0];
            }
        }
        all_primitives.extend(prims);
    }
    // Ensure every transfer is in at least one primitive (coverage invariant).
    let covered: std::collections::HashSet<usize> = all_primitives
        .iter()
        .flat_map(|p| p.transfer_refs.iter().map(|r| r.0))
        .collect();
    let missing: Vec<primitives::TransferRef> = (0..transfers.len())
        .filter(|ix| !covered.contains(ix))
        .map(primitives::TransferRef)
        .collect();
    if !missing.is_empty() {
        all_primitives.push(primitives::Primitive::new(
            primitives::PrimitiveKind::Unclassified,
            vec![],
            vec![],
            missing,
        ));
    }
    all_primitives = canonicalize_primitives(all_primitives, transfers.len());
    primitives::validate_primitive_deltas(&flow, &transfers, &all_primitives);
    (outcome, gas, movements, transfers, flow, all_primitives)
}

/// Run the pipeline and Layer 4 primitive detection.
/// Primitives are computed per connected component (TransferGraph), then merged.
/// When `config.external_boundary` is set, primitives get `involved_external_addresses`.
pub fn run_with_primitives(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
) {
    let movements = reconstruct_movements(&raw);
    run_with_primitives_from_movements(raw, config, movements)
}
