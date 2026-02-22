//! Layer 5 — Strategy classification entry point.
//! Pure, deterministic, side-effect free.

use super::classification::{StrategyClassification, StrategyContext};
use super::outcome::detect_outcome;
use super::supply::detect_supply;
use super::topology::detect_topology;

/// Classify a transaction's strategy from primitives and flow deltas.
/// Each sub-detector is pure and order independent; output is deterministic for identical input.
pub fn classify(context: &StrategyContext) -> StrategyClassification {
    StrategyClassification {
        topology: detect_topology(context),
        outcome: detect_outcome(&context.deltas),
        supply: detect_supply(&context.primitives),
    }
}
