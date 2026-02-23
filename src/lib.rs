//! Paralens: deterministic L1–L6 value-flow and semantic engine.

pub mod engine;
pub mod ingest;
pub mod query;
pub mod semantic;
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
pub use semantic::{
    resolve_actor_type, infer_category_from_name_tag, AddressRegistry,
    build_counterparties, classify_semantic, token_deltas_by_address,
    build_economic_context, infer_strategy_from_economic, BurnEvent, EconomicContext,
    EconomicStrategyDetector, MintEvent,
    AddressCategory, ActorType, CounterpartyInfo, SemanticClassification, SemanticStrategy,
    TransactionRole,
};
/// Run the full pipeline through Layer 6: L0–L4 plus semantic classification.
/// When `registry` is `None`, all addresses are treated as `AddressCategory::Unknown`.
pub fn run_with_semantic(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
    registry: Option<&AddressRegistry>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    SemanticClassification,
) {
    let initiator = raw.from;
    let (outcome, gas, movements, transfers, flow, primitives) =
        run_with_primitives(raw, config);
    let category_of = |addr| {
        registry
            .map(|r| r.category(addr))
            .unwrap_or(AddressCategory::Unknown)
    };
    let semantic = classify_semantic(&flow, &primitives, initiator, category_of);
    (
        outcome,
        gas,
        movements,
        transfers,
        flow,
        primitives,
        semantic,
    )
}

pub use stratergy_topology::{
    classify as classify_strategy,
    classify_system, classify_transaction, compute_metadata, is_system_operation,
    OutcomeKind, StrategyClassification, StrategyContext, SupplyEffect,
    SystemOperationKind, TopologyKind, TransactionClass, TransactionMetadata, TxContext,
};
