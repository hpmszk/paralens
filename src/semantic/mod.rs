//! Layer 6A — Semantic strategy (label-free).
//!
//! Infers SemanticStrategy from flow + primitives + initiator only. No registry or labels.

pub mod counterparty;
mod economic;
mod narrative;
mod narrative_types;
pub mod routing_evidence;
pub mod scorer;
pub mod scorers;
pub mod signals;
mod strategy;
mod summary;
mod types;

pub use economic::{
    build_economic_context, capital_cycle, cycle_assets, infer_strategy_from_economic,
    initiator_has_round_trip, initiator_net_near_zero, BurnEvent, EconomicContext,
    EconomicStrategyDetector, MintEvent,
};
pub use narrative::build_economic_narrative;
pub use routing_evidence::{compute_routing_arbitrage_evidence, RoutingArbitrageEvidence};
pub use narrative_types::{
    CapitalModel, CoreStrategy, EconomicNarrative, FundingStrategy, NarrativeSupplyEffect,
    ProfitSummary, RouteStep, StrategyDimensions,
};
pub use scorer::{
    ActivatedStrategy, ClassificationConfidence, CompositeComplexity, GateDecision, ScorerConfig,
    SignalResult, SignalTier, StrategyEvidenceBreakdown, StrategyResult, StrategyScore,
    StrategyScorer,
};
pub use signals::{CapitalSource, ProtocolSemanticEvidence, ScoringContext};
pub(crate) use strategy::classify_semantic_pipeline_owned;
pub use strategy::{classify_semantic, classify_semantic_with_context, token_deltas_by_address};
pub use summary::build_economic_summary;
pub use types::{
    CapitalSourceKind, CounterpartyRole, DebtLifecycle, EconomicMeta, EconomicSummary,
    LiquidityInteraction, MarketInteraction, SemanticClassification, SemanticStrategy,
};
