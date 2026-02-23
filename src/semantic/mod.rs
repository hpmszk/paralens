//! Layer 6 — Semantic attribution and actor modeling.
//!
//! **Two independent subsystems:**
//!
//! 1. **Economic Strategy Engine (6A, label-free)**  
//!    Input: PrimitiveKind, token_deltas, mint/burn metadata, flow topology.  
//!    Output: SemanticStrategy. No labels required.
//!
//! 2. **Actor Attribution Engine (6B, label-based)**  
//!    Input: initiator address + address registry.  
//!    Output: ActorType, CounterpartyInfo. Labels answer "who did this?", not "what happened?".
//!
//! Does **not** reinterpret raw transfers or override PrimitiveKind.

mod actor;
mod economic;
mod registry;
mod strategy;
mod types;

pub use actor::resolve_actor_type;
pub use economic::{
    build_economic_context, infer_strategy_from_economic, BurnEvent, EconomicContext,
    EconomicStrategyDetector, MintEvent,
};
pub use registry::{infer_category_from_name_tag, AddressRegistry};
pub use strategy::{
    build_counterparties, classify_semantic, token_deltas_by_address,
};
pub use types::{
    AddressCategory, ActorType, CounterpartyInfo, SemanticClassification, SemanticStrategy,
    TransactionRole,
};
