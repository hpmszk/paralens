//! Layer 6B — Registry-driven contextual intent.
//!
//! L6A remains structural truth. L6B adds deterministic protocol-context overlays
//! from registry + transfer/primitive patterns.

use std::collections::{HashMap, HashSet};

use alloy_primitives::Address;

use crate::registry::ProtocolCategory;
use crate::semantic::CounterpartyRole;

pub mod compose;
pub mod compute;
pub mod rules;

pub use compose::compose_intent_label;
pub use compute::compute_registry_intent;
pub use rules::detect_registry_intents;

/// Flow direction for registry intents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    In,
    Out,
    Both,
    /// Zero value-flow for this category; skip intent emission.
    None,
}

/// Distinguishes addresses unknown to registry vs known categorized values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CounterpartyCategory {
    Known(ProtocolCategory),
    Unknown,
}

/// Value-flow per category from initiator perspective.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CategoryFlow {
    pub inflow_usd: f64,
    pub outflow_usd: f64,
}

impl CategoryFlow {
    pub fn total_usd(&self) -> f64 {
        self.inflow_usd + self.outflow_usd
    }
}

/// Derive direction from a category flow.
pub fn direction_from_flow(flow: &CategoryFlow) -> Direction {
    match (flow.inflow_usd > 0.0, flow.outflow_usd > 0.0) {
        (true, false) => Direction::In,
        (false, true) => Direction::Out,
        (true, true) => Direction::Both,
        (false, false) => Direction::None,
    }
}

/// Routing classification. Aggregator dominates when both are present.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoutingType {
    Aggregator,
    DirectDex,
}

/// Contextual intents (composable overlays).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RegistryIntent {
    CexInteraction(Direction),
    BridgeInteraction(Direction),
    NftTrade,
    VaultInteraction(Direction),
    LstInteraction(Direction),
    LendingInteraction(Direction),
    PerpsInteraction,
    AggregatorRouted,
    DexRouted,
}

/// Intent confidence tiers (fixed constants only).
pub const CONFIDENCE_HIGH: f32 = 0.9;
pub const CONFIDENCE_MEDIUM: f32 = 0.7;
pub const CONFIDENCE_LOW: f32 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub struct RegistryIntentScore {
    pub intent: RegistryIntent,
    pub confidence: f32,
}

/// Enriched counterparty view for downstream consumers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrichedCounterparty {
    pub address: Address,
    pub category: CounterpartyCategory,
    pub protocol_name: Option<String>,
    pub contract_label: Option<String>,
    pub role: CounterpartyRole,
    pub direction: Direction,
}

/// Aggregated transaction-level L6B signals.
#[derive(Clone, Debug)]
pub struct RegistrySignals {
    pub categories_hit: HashSet<ProtocolCategory>,
    pub category_flows: HashMap<ProtocolCategory, CategoryFlow>,
    pub dominant_category: Option<ProtocolCategory>,
    pub category_transitions: HashSet<(ProtocolCategory, ProtocolCategory)>,
    pub routing: Option<RoutingType>,
    pub counterparties: Vec<EnrichedCounterparty>,
}

#[derive(Clone, Debug)]
pub struct RegistryMeta {
    pub version: String,
    pub hash: [u8; 32],
    pub address_count: usize,
}

#[derive(Clone, Debug)]
pub struct RegistryIntentOutput {
    pub signals: RegistrySignals,
    pub intents: Vec<RegistryIntentScore>,
    pub registry_meta: RegistryMeta,
}

#[cfg(test)]
mod tests {
    use super::{direction_from_flow, CategoryFlow, Direction};

    #[test]
    fn direction_from_flow_zero_returns_none() {
        let flow = CategoryFlow::default();
        assert_eq!(direction_from_flow(&flow), Direction::None);
    }

    #[test]
    fn direction_from_flow_both() {
        let flow = CategoryFlow {
            inflow_usd: 1.0,
            outflow_usd: 2.0,
        };
        assert_eq!(direction_from_flow(&flow), Direction::Both);
    }
}
