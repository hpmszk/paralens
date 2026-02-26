//! Layer 5 — Strategy classification output types.
//! Deterministic structural + algebraic classification over primitives and flow deltas.

use crate::engine::{FlowState, Primitive};

/// Input to Layer 5: primitives (L4) and flow state (L3) providing per (address, asset) deltas.
#[derive(Clone, Debug)]
pub struct StrategyContext {
    pub primitives: Vec<Primitive>,
    /// Flow matrix Δ: per (address, asset) net. Implemented as L3 FlowState.
    pub deltas: FlowState,
}

/// Full strategy classification: topology, outcome, and supply effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrategyClassification {
    pub topology: TopologyKind,
    pub outcome: OutcomeKind,
    pub supply: SupplyEffect,
}

/// Structural graph shape only. Does not encode profit or supply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TopologyKind {
    PureTransfer,
    MultiTransfer,
    SingleExchange,
    MultiExchange,
    RoundTrip,
    Complex,
}

/// Outcome computed purely from Δ (no prices).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutcomeKind {
    Neutral,
    NetPositive,
    NetNegative,
    Mixed,
}

/// Supply effect derived from Mint/Burn primitives only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SupplyEffect {
    None,
    MintOnly,
    BurnOnly,
    MintAndBurn,
    MintAndFlow,
    BurnAndFlow,
}
