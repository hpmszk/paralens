//! Balance simulation scaffold for capital-at-risk analysis.
//!
//! STEP 1 SCAFFOLD ONLY:
//! - Function signatures only.
//! - No computation logic (calls will panic).
//! This avoids silent behavior changes while giving later phases
//! a clear extension point.

use crate::engine::Primitive;
use crate::pnl::types::TransactionPnL;

/// Result of a capital-at-risk simulation for a single transaction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapitalAtRisk {
    /// Peak capital at risk in USD, when defined.
    pub peak_capital_at_risk_usd: Option<f64>,
    /// Optional machine-readable reason when the value is None.
    pub reason_code: Option<String>,
}

/// Simulate peak capital at risk over the execution of a transaction.
///
/// STEP 1: this function is intentionally unimplemented. Any use before
/// Phase 3 wiring would be a bug and must be made explicit.
pub fn simulate_peak_capital_at_risk(
    _pnl: &TransactionPnL,
    _primitives: &[Primitive],
) -> CapitalAtRisk {
    unimplemented!("simulate_peak_capital_at_risk is not implemented yet (Phase 3 feature)");
}

