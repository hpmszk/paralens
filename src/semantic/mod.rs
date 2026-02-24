//! Layer 6A — Semantic strategy (label-free).
//!
//! Infers SemanticStrategy from flow + primitives + initiator only. No registry or labels.

mod economic;
mod narrative;
mod narrative_types;
mod strategy;
mod summary;
mod types;

pub use economic::{
    build_economic_context, capital_cycle, cycle_assets, infer_strategy_from_economic,
    initiator_has_round_trip, initiator_net_near_zero, BurnEvent, EconomicContext,
    EconomicStrategyDetector, MintEvent,
};
pub use strategy::{classify_semantic, token_deltas_by_address};
pub use summary::build_economic_summary;
pub use narrative::build_economic_narrative;
pub use narrative_types::{
    CapitalModel, CoreStrategy, EconomicNarrative, FundingStrategy, NarrativeSupplyEffect,
    ProfitSummary, RouteStep, StrategyDimensions,
};
pub use types::{
    CounterpartyRole, EconomicSummary, SemanticClassification, SemanticStrategy,
};
