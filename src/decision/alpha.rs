use super::types::{PersonaClassification, ProtocolRole, ProtocolRoleEntry, WalletPersona};

pub fn compute_followability(persona: &PersonaClassification) -> f64 {
    let base = match persona.persona {
        WalletPersona::SmartMoney => 0.78,
        WalletPersona::Whale => 0.68,
        WalletPersona::Retail => 0.40,
        WalletPersona::Bot => 0.30,
    };
    if persona.degraded_mode {
        (base - 0.15_f64).max(0.0_f64)
    } else {
        base
    }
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
    // Contract: adjusted opportunity is derived only from raw opportunity + alpha modifiers.
    let blend = 0.45 * raw_opportunity + 0.35 * followability + 0.20 * timing_edge;
    blend.clamp(0.0, 1.0)
}

pub fn compute_alpha_strength(raw_opportunity: f64, followability: f64, timing_edge: f64) -> f64 {
    // Contract: alpha is computed from raw opportunity (not adjusted) to prevent double counting.
    let alpha = 0.40 * raw_opportunity + 0.35 * followability + 0.25 * timing_edge;
    alpha.clamp(0.0, 1.0)
}
