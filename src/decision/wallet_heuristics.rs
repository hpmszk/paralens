use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;
use crate::protocol_intelligence::ProtocolIntelligence;
use crate::SemanticClassification;

use super::types::{PersonaClassification, ProtocolIdentity, ProtocolRoleEntry, WalletPersona};

pub fn classify_persona(
    _semantic: &SemanticClassification,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    protocol_intel: &ProtocolIntelligence,
    protocol_roles: &[ProtocolRoleEntry],
) -> PersonaClassification {
    let mut degraded_reasons = Vec::new();
    if derived.is_none() {
        degraded_reasons.push("missing_derived_metrics".to_string());
    }
    if pnl.is_none() {
        degraded_reasons.push("missing_pnl".to_string());
    }
    if protocol_intel.address_roles.is_empty() && protocol_roles.is_empty() {
        degraded_reasons.push("missing_protocol_roles".to_string());
    }
    if !protocol_roles.is_empty()
        && protocol_roles
            .iter()
            .all(|entry| entry.identity == ProtocolIdentity::Unknown)
    {
        degraded_reasons.push("unresolved_protocol_identity".to_string());
    }
    if protocol_roles
        .iter()
        .any(|entry| entry.confidence < 0.50 && entry.identity != ProtocolIdentity::Known)
    {
        degraded_reasons.push("low_confidence_protocol_identity".to_string());
    }

    let capital = derived.map(|d| d.capital_deployed_usd).unwrap_or(0.0);
    let route_hops = derived.map(|d| d.hop_count).unwrap_or(0);
    let confidence_penalty = (degraded_reasons.len() as f64 * 0.08).clamp(0.0, 0.40);
    let confidence = (0.78 - confidence_penalty).clamp(0.30, 0.90);

    let persona = if capital >= 500_000.0 {
        WalletPersona::Whale
    } else if route_hops >= 4 || protocol_intel.has_only_router_roles() {
        WalletPersona::Bot
    } else if capital >= 50_000.0 {
        WalletPersona::SmartMoney
    } else {
        WalletPersona::Retail
    };

    PersonaClassification {
        persona,
        confidence,
        degraded_mode: !degraded_reasons.is_empty(),
        degraded_reasons,
    }
}
