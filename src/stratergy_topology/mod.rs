//! Layer 5 — Strategy classification (topology-based).
//!
//! Converts FlowState (L3) + PrimitiveSet (L4) into a deterministic structural and algebraic
//! classification. Protocol agnostic, router invariant, ABI and price independent.
//!
//! Does **not** detect staking, bridges, MEV, liquidations, or intent; those belong to Layer 6.

mod classification;
mod detector;
mod outcome;
mod supply;
mod topology;

pub use classification::{
    OutcomeKind, StrategyClassification, StrategyContext, SupplyEffect, TopologyKind,
};
pub use detector::classify;
