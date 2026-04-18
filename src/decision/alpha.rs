use crate::SemanticClassification;

use super::types::{ProtocolRole, ProtocolRoleEntry};

/// Copyability / “follow the wallet” prior from L6 intent and ambiguity (no per-tx persona).
pub fn compute_followability(semantic: &SemanticClassification) -> f64 {
    use crate::Intent;
    let mut base = match semantic.intent {
        Intent::Extract => 0.78,
        Intent::Swap | Intent::Bridge => 0.55,
        Intent::ManagePosition | Intent::ProvideLiquidity | Intent::WithdrawLiquidity => 0.65,
        Intent::Borrow | Intent::Repay => 0.50,
        Intent::Transfer => 0.45,
        Intent::Unknown => 0.40,
    };
    if semantic.decision_ambiguous {
        base = (base - 0.15_f64).max(0.0_f64);
    }
    base
}

pub fn compute_timing_edge(protocol_roles: &[ProtocolRoleEntry]) -> f64 {
    if protocol_roles.is_empty() {
        return 0.35;
    }

    if protocol_roles.iter().any(|entry| entry.role == ProtocolRole::Unknown) {
        return 0.30;
    }

    if protocol_roles
        .iter()
        .any(|entry| entry.role == ProtocolRole::Aggregator)
    {
        0.45
    } else {
        0.55
    }
}

pub fn apply_opportunity_adjustment(raw_opportunity: f64, followability: f64, timing_edge: f64) -> f64 {
    let blend = 0.45 * raw_opportunity + 0.35 * followability + 0.20 * timing_edge;
    blend.clamp(0.0, 1.0)
}

pub fn compute_alpha_strength(raw_opportunity: f64, followability: f64, timing_edge: f64) -> f64 {
    let alpha = 0.40 * raw_opportunity + 0.35 * followability + 0.25 * timing_edge;
    alpha.clamp(0.0, 1.0)
}
