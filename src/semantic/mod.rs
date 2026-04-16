//! Layer 6A — Semantic strategy (label-free).
//!
//! Infers SemanticStrategy from flow + primitives + initiator only. No registry or labels.

mod economic;
mod narrative;
mod narrative_types;
pub mod routing_evidence;
pub mod arbitration;
pub mod scorer;
pub mod scorers;
pub mod signals;
mod strategy;
mod summary;
mod types;

pub use economic::{
    build_economic_context, capital_cycle, cycle_assets, initiator_has_round_trip,
    initiator_net_near_zero, BurnEvent, EconomicContext, MintEvent,
};
pub use narrative::build_economic_narrative;
pub(crate) use narrative::narrative_fallback_hint_for_ctx;
pub use routing_evidence::{compute_routing_arbitrage_evidence, RoutingArbitrageEvidence};
pub use narrative_types::{
    CapitalModel, EconomicNarrative, FundingStrategy, NarrativeSupplyEffect, ProfitSummary, RouteStep,
    StrategyDimensions,
};
pub use scorer::{
    ActivatedStrategy, ClassificationConfidence, CompositeComplexity, GateDecision, ScorerConfig,
    SignalResult, SignalTier, StrategyEvidenceBreakdown, StrategyResult, StrategyScore,
    StrategyScorer,
};
pub use signals::{PriceHintContext, ProtocolSemanticEvidence, ScoringContext};
pub(crate) use strategy::classify_semantic_pipeline_owned;
pub use strategy::{
    classify_semantic, classify_semantic_with_context, recompute_intent_with_context,
    token_deltas_by_address,
};
pub use summary::build_economic_summary;
pub use types::{
    CapitalSourceKind, CounterpartyRole, DebtLifecycle, EconomicMeta, EconomicSummary, Intent,
    L7Hints, LabelAgreement, LabelSource, LiquidityInteraction, MarketInteraction,
    SemanticClassification, SemanticStrategy, UserBoundaryDerivationKind,
};
