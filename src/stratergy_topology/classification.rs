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
    pub regime: StructuralRegime,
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

/// Regime used to gate semantic scorer competition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StructuralRegime {
    General,
    TransferOnly,
    ExchangeOnly,
    SupplyExpansion,
    SupplyContraction,
    LiquidationLike,
    FlashLike,
}

/// Derive the structural regime from Layer 5 axes.
pub fn derive_regime(
    topology: TopologyKind,
    _outcome: OutcomeKind,
    supply: SupplyEffect,
) -> StructuralRegime {
    use StructuralRegime as R;
    use SupplyEffect as S;
    use TopologyKind as T;
    match (topology, supply) {
        (T::RoundTrip, S::MintAndBurn | S::MintAndFlow | S::BurnAndFlow) => R::FlashLike,
        (T::PureTransfer | T::MultiTransfer, S::None) => R::TransferOnly,
        (T::SingleExchange | T::MultiExchange, S::None) => R::ExchangeOnly,
        (_, S::MintOnly | S::MintAndFlow) => R::SupplyExpansion,
        (_, S::BurnOnly) => R::SupplyContraction,
        (_, S::BurnAndFlow) => R::LiquidationLike,
        _ => R::General,
    }
}
