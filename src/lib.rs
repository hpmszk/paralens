//! Paralens: deterministic L1–L6 value-flow and semantic engine,
//! with optional L7 valuation & PnL.

pub mod api;
pub mod asset_metadata;
pub mod attribution;
pub mod block_context;
pub mod cache;
pub mod classify;
pub mod decision;
pub mod economic_state;
pub mod engine;
pub mod ingest;
pub mod pipeline;
pub mod pnl;
pub mod protocol_intelligence;
pub mod query;
pub mod registry;
pub mod registry_intent;
pub mod semantic;
pub mod stratergy_topology;
pub mod tracing;
pub mod tx_analysis;
pub mod actor;
pub use actor::{
    AddressRoleClassifier, EconomicRole, TransactionRoles, PROFIT_DUST_THRESHOLD_USD,
};

pub use stratergy_topology::{
    classify as classify_strategy, classify_system, classify_transaction, compute_metadata,
    is_system_operation, OutcomeKind, StrategyClassification, StrategyContext, StructuralRegime,
    SupplyEffect, SystemOperationKind, TopologyKind, TransactionClass, TransactionMetadata, TxContext,
};
pub use tx_analysis::{EngineOutput, TxAnalysis, TxIdentity};

pub use engine::{
    classification_hash, detect_all, raw_transaction_from_hypersync,
    reconstruct_movements_attempted, reconstruct_movements_attributed, run, run_from_movements,
    run_with_causal_pipeline, run_with_primitives, run_with_primitives_from_movements,
    validate_primitive_deltas,
    AssetSortKey, AttachmentMatchKind, BoundaryError, CausalEdge, CausalPipelineReport, EngineConfig,
    ExecutionGraphMetadata, ExecutionOutcome, FlowEntry, FlowState, GasAccounting, Movement,
    MovementSource, NormalizedTransferView, Primitive, PrimitiveKind, RawBlockMeta, RawTransaction,
    Transfer, TransferAttachment, TransferGraph, TransferRef,
};
pub use attribution::{
    attribute_from_call_tree, attribute_from_call_tree_with_context, reconcile_attributed_logs_to_receipt, validate_attribution,
    AttributedLog, AttributedTransaction, AttributedTransfer, AttributionError, CallType,
    DataQuality, ExecutionFrame,
};
pub use cache::{MemoryTraceCache, TraceCache};
pub use classify::{classify_truth_requirement, L1ReconstructionProvenance, TruthRequirement};
pub use ingest::{
    bundle_from_response, raw_transaction_from_bundle, transaction_hashes_from_response,
    HypersyncTxBundle,
};
pub use pipeline::{PipelineConfig, PipelineError, PipelineRunner};
pub use tracing::{
    trace_rpc_url_from_env, GethTraceClient, NormalizedCallFrame, ProviderId, TraceError, TraceRpc,
};
pub use query::{traces_for_block_range_query, transaction_by_hash_query, wallet_enrichment_query};
pub use semantic::{
    build_economic_context,
    build_economic_narrative,
    build_economic_summary,
    classify_semantic,
    classify_semantic_with_context,
    compute_routing_arbitrage_evidence,
    recompute_intent_with_context,
    token_deltas_by_address,
    // SCORE v2 types
    ActivatedStrategy,
    BurnEvent,
    CapitalModel,
    CapitalSourceKind,
    ClassificationConfidence,
    CompositeComplexity,
    CounterpartyRole,
    DebtLifecycle,
    EconomicContext,
    EconomicMeta,
    EconomicNarrative,
    EconomicSummary,
    FundingStrategy,
    GateDecision,
    Intent,
    L7Hints,
    LabelAgreement,
    LabelSource,
    LiquidityInteraction,
    MarketInteraction,
    MintEvent,
    NarrativeSupplyEffect,
    ProfitSummary,
    PriceHintContext,
    ProtocolSemanticEvidence,
    RouteStep,
    RoutingArbitrageEvidence,
    ScorerConfig,
    ScoringContext,
    SemanticClassification,
    SemanticStrategy,
    UserBoundaryDerivationKind,
    SignalResult,
    SignalTier,
    StrategyDimensions,
    StrategyEvidenceBreakdown,
    StrategyResult,
    StrategyScore,
    StrategyScorer,
};
pub use economic_state::{
    build_economic_state, ActorAttribution, EconomicClosure, EconomicEvidence, EconomicState, NetDeltaVector,
};
pub use economic_state::derive::{derive_from_economic_state, EconomicStateDerivation};

use std::sync::Arc;

/// When [`trace_rpc_url_from_env`] is set, runs [`PipelineRunner`] (Geth
/// `debug_traceTransaction` with `callTracer` + withLog, then attribution) when
/// [`classify_truth_requirement`] is not pure heuristic. Otherwise same as
/// [`run_with_primitives`]. On trace or client init errors, falls back to Hypersync-only L1.
pub async fn run_with_primitives_traced(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    L1ReconstructionProvenance,
) {
    if trace_rpc_url_from_env().is_none() {
        let (a, b, c, d, e, f) = run_with_primitives(raw, config);
        return (
            a,
            b,
            c,
            d,
            e,
            f,
            L1ReconstructionProvenance::HypersyncHeuristic,
        );
    }
    if let Ok(client) = GethTraceClient::from_env() {
        let truth = classify_truth_requirement(&raw);
        let runner = PipelineRunner::new(
            Arc::new(client),
            Arc::new(MemoryTraceCache::new()),
            1,
        );
        match runner.run(&raw, false).await {
            Ok((movements, quality)) => {
                let prov = match truth {
                    TruthRequirement::Heuristic => {
                        L1ReconstructionProvenance::PipelineHeuristic { quality }
                    }
                    TruthRequirement::Truth => L1ReconstructionProvenance::Attributed { quality },
                };
                let (a, b, c, d, e, f) = run_with_primitives_from_movements(raw, config, movements);
                return (a, b, c, d, e, f, prov);
            }
            Err(err) => {
                log::warn!(
                    "truth-path trace pipeline failed ({err:?}), falling back to Hypersync/heuristic L1"
                );
                let (a, b, c, d, e, f) = run_with_primitives(raw, config);
                return (
                    a,
                    b,
                    c,
                    d,
                    e,
                    f,
                    L1ReconstructionProvenance::FallbackHeuristic {
                        reason: err.to_string(),
                    },
                );
            }
        }
    } else {
        log::warn!(
            "trace RPC env is set but GethTraceClient::from_env failed; falling back to Hypersync/heuristic L1"
        );
    }
    let (a, b, c, d, e, f) = run_with_primitives(raw, config);
    (
        a,
        b,
        c,
        d,
        e,
        f,
        L1ReconstructionProvenance::FallbackHeuristic {
            reason: "GethTraceClient::from_env".to_string(),
        },
    )
}

/// [`run_with_semantic`] on top of [`run_with_primitives_traced`]; use with async context when
/// Chainnodes / trace RPC is configured.
pub async fn run_with_semantic_traced(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    SemanticClassification,
    TransactionClass,
    L1ReconstructionProvenance,
) {
    let initiator = raw.from;
    let block_miner = raw.miner;
    let is_contract_creation = raw.to.is_none();
    let tx_action = protocol_intelligence::detect_protocol_action(&raw);
    let (outcome, gas, movements, transfers, flow, primitives, l1) =
        run_with_primitives_traced(raw, config).await;
    let tx_class = classify_transaction(TxContext {
        transfers: &transfers,
        primitives: &primitives,
        deltas: &flow,
        is_contract_creation,
    });
    let intel = protocol_intelligence::ProtocolIntelligence::build(&flow, tx_action);
    let structural_profile = classify_strategy(&StrategyContext {
        primitives: primitives.clone(),
        deltas: flow.clone(),
    });
    let execution_graph = TransferGraph::build_from_transfers(&transfers).metadata();
    let semantic = semantic::classify_semantic_pipeline_owned(
        &flow,
        &primitives,
        initiator,
        &transfers,
        structural_profile,
        execution_graph,
        block_miner,
        Some(&intel),
        None,
        None,
    );
    (
        outcome,
        gas,
        movements,
        transfers,
        flow,
        primitives,
        semantic,
        tx_class,
        l1,
    )
}

/// Run the full pipeline through Layer 6A: L0–L4 plus semantic classification (no registry).
pub fn run_with_semantic(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    SemanticClassification,
    TransactionClass,
) {
    let initiator = raw.from;
    let block_miner = raw.miner;
    let is_contract_creation = raw.to.is_none();

    // Extract protocol action from tx-level data before consuming it.
    let tx_action = protocol_intelligence::detect_protocol_action(&raw);

    let (outcome, gas, movements, transfers, flow, primitives) = run_with_primitives(raw, config);

    let tx_class = classify_transaction(TxContext {
        transfers: &transfers,
        primitives: &primitives,
        deltas: &flow,
        is_contract_creation,
    });

    // Build full protocol intelligence with flow data.
    let intel = protocol_intelligence::ProtocolIntelligence::build(&flow, tx_action);

    let structural_profile = classify_strategy(&StrategyContext {
        primitives: primitives.clone(),
        deltas: flow.clone(),
    });
    let execution_graph = TransferGraph::build_from_transfers(&transfers).metadata();
    let semantic = semantic::classify_semantic_pipeline_owned(
        &flow,
        &primitives,
        initiator,
        &transfers,
        structural_profile,
        execution_graph,
        block_miner,
        Some(&intel),
        None,
        None,
    );
    (
        outcome,
        gas,
        movements,
        transfers,
        flow,
        primitives,
        semantic,
        tx_class,
    )
}

/// Same as [`run_with_semantic`], plus a bundled [`TxAnalysis`] for the decision/API track (Phase 5).
///
/// The analysis clones semantic state once into the bundle; returned `SemanticClassification` is
/// unchanged so existing call sites keep working.
pub fn run_with_tx_analysis(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    SemanticClassification,
    TransactionClass,
    TxAnalysis,
) {
    let raw_id = raw.clone();
    let (outcome, gas, movements, transfers, flow, primitives, semantic, tx_class) =
        run_with_semantic(raw, config);
    let analysis = TxAnalysis::assemble(
        &raw_id,
        &outcome,
        &gas,
        &tx_class,
        &semantic,
        None,
    );
    (
        outcome,
        gas,
        movements,
        transfers,
        flow,
        primitives,
        semantic,
        tx_class,
        analysis,
    )
}

pub use pnl::{
    compute_execution_quality_async, AssetPnL, ConfidenceTier, ExecutionQuality,
    LayeredPriceResolver, PriceError, PriceProvider, PriceQuote, PriceSource, TransactionPnL,
    ValuationConfidence, ValuationMethod,
};

pub use api::{
    all_decision_signals, serialize_analytics, serialize_decision, serialize_evidence, Action,
    AnalyticsResponse, AssetItem, CounterpartyItem, DecisionCategory, DecisionResponse, EconSummary,
    EvidenceExecutionGraph, EvidenceGas, EvidencePnl, EvidencePrimitive, EvidenceRegistryIntent,
    EvidenceResponse, EvidenceTransfer, ExecutionQualityBlock, FullEconomics, GasDetail, RouteItem,
    SignalItem, SignalKindLabel, StructuralDetail, TxClassLabel, TxStatus,
};
pub use asset_metadata::{fetch_asset_metadata_for_response, AssetMetadata, AssetMetadataMap};
pub use decision::{
    build_decision_view, build_decision_view_from_analysis, ActionType, DecisionCalibrationConfig,
    DecisionSignal, DecisionViewObservability, EconomicVerdict, EdgeClass, FailureMode, FinalDecision,
    ProtocolIdentity, RankedSignals, TxDecisionView, TxScores,
};
pub use protocol_intelligence::{
    AddressRole, AddressRoleRegistry, ProtocolAction, ProtocolIntelligence,
    ReceiptTokenRegistry, apply_overrides, classify_address, detect_protocol_action,
    is_receipt_token,
};
pub use registry::{JsonProtocolRegistry, ProtocolCategory, ProtocolInfo, ProtocolRegistry};
pub use registry_intent::{
    compose_intent_label, compute_registry_intent, CategoryFlow, CounterpartyCategory, Direction,
    EnrichedCounterparty, RegistryIntent, RegistryIntentOutput, RegistryIntentScore, RegistryMeta,
    RegistrySignals, RoutingType,
};

/// Run the full pipeline through Layer 7: L0–L6 plus valuation & PnL.
///
/// Requires an async `PriceProvider` (e.g. `LayeredPriceResolver`).
/// When [`trace_rpc_url_from_env`] is set, L0–L6 use [`run_with_semantic_traced`]
/// (Chainnodes / `debug_traceTransaction` truth path when required); otherwise [`run_with_semantic`].
/// Only the L7 pricing step is inherently async.
pub async fn run_with_pnl(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
    price_provider: &dyn PriceProvider,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    SemanticClassification,
    TransactionClass,
    TransactionPnL,
    TxAnalysis,
    L1ReconstructionProvenance,
) {
    let raw_id = raw.clone();
    let block_number = raw.block_number;
    let (outcome, gas, movements, transfers, flow, primitives, semantic, tx_class, l1) =
        if trace_rpc_url_from_env().is_some() {
            run_with_semantic_traced(raw, config).await
        } else {
            let (o, g, m, t, f, p, s, c) = run_with_semantic(raw, config);
            (
                o,
                g,
                m,
                t,
                f,
                p,
                s,
                c,
                L1ReconstructionProvenance::HypersyncHeuristic,
            )
        };
    let pnl = pnl::compute_pnl(
        block_number,
        &flow,
        &transfers,
        &primitives,
        &semantic,
        &gas,
        price_provider,
    )
    .await;
    let analysis = TxAnalysis::assemble(
        &raw_id,
        &outcome,
        &gas,
        &tx_class,
        &semantic,
        Some(&pnl),
    );
    (
        outcome,
        gas,
        movements,
        transfers,
        flow,
        primitives,
        semantic,
        tx_class,
        pnl,
        analysis,
        l1,
    )
}
