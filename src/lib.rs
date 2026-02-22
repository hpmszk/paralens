//! Paralens: deterministic L1–L3 value-flow engine.

pub mod engine;
pub mod ingest;
pub mod query;
pub mod stratergy_topology;

pub use engine::{
    run, run_with_primitives, ExecutionOutcome, GasAccounting, RawTransaction, Movement, Transfer,
    FlowState, FlowEntry, BoundaryError, raw_transaction_from_hypersync, detect_all, Primitive,
    PrimitiveKind, TransferRef, classification_hash, validate_primitive_deltas,
    reconstruct_movements_attempted, EngineConfig,
};
pub use ingest::{
    bundle_from_response, raw_transaction_from_bundle, transaction_hashes_from_response,
    HypersyncTxBundle,
};
pub use query::{transaction_by_hash_query, traces_for_block_range_query, wallet_enrichment_query};
pub use stratergy_topology::{
    classify as classify_strategy,
    classify_system, classify_transaction, compute_metadata, is_system_operation,
    OutcomeKind, StrategyClassification, StrategyContext, SupplyEffect,
    SystemOperationKind, TopologyKind, TransactionClass, TransactionMetadata, TxContext,
};
