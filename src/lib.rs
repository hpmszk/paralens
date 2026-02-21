//! Paralens: deterministic L1–L3 value-flow engine.

pub mod engine;
pub mod ingest;
pub mod query;

pub use engine::{
    run, run_with_primitives, ExecutionOutcome, RawTransaction, Movement, Transfer, FlowState,
    FlowEntry, BoundaryError, raw_transaction_from_hypersync, detect_all, Primitive, PrimitiveKind,
    TransferRef, reconstruct_movements_attempted, gas_burn_movement, EngineConfig,
};
pub use ingest::{bundle_from_response, HypersyncTxBundle, raw_transaction_from_bundle};
pub use query::{transaction_by_hash_query, traces_for_block_range_query, wallet_enrichment_query};
