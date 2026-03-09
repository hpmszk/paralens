//! Layer 5 — Strategy classification entry point.
//! Pure, deterministic, side-effect free.

use super::classification::{derive_regime, StrategyClassification, StrategyContext};
use super::outcome::detect_outcome;
use super::supply::detect_supply;
use super::topology::detect_topology;

/// Classify a transaction's strategy from primitives and flow deltas.
/// Each sub-detector is pure and order independent; output is deterministic for identical input.
pub fn classify(context: &StrategyContext) -> StrategyClassification {
    let topology = detect_topology(context);
    let outcome = detect_outcome(&context.deltas);
    let supply = detect_supply(&context.primitives);
    StrategyClassification {
        topology,
        outcome,
        supply,
        regime: derive_regime(topology, outcome, supply),
    }
}
