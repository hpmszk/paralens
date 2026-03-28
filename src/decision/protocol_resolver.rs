use alloy_primitives::Address;

use crate::semantic::CounterpartyRole;
use crate::protocol_intelligence::{AddressRole, ProtocolIntelligence};
use crate::registry::{ProtocolCategory, ProtocolRegistry};
use crate::SemanticClassification;

use super::types::{addr_hex, ProtocolIdentity, ProtocolRole, ProtocolRoleEntry};

pub fn resolve_all_roles(
    counterparties: &[Address],
    registry: &dyn ProtocolRegistry,
    protocol_intel: &ProtocolIntelligence,
    semantic: &SemanticClassification,
) -> Vec<ProtocolRoleEntry> {
    let counterparty_role_map: std::collections::HashMap<Address, CounterpartyRole> = semantic
        .economic_summary
        .counterparty_roles
        .iter()
        .copied()
        .collect();
    let mut out = Vec::new();
    for address in counterparties {
        if let Some(info) = registry.lookup_protocol(address) {
            out.push(ProtocolRoleEntry {
                address: addr_hex(address),
                protocol_name: Some(info.name),
                identity: ProtocolIdentity::Known,
                role: map_registry_role(info.category),
                confidence: 0.95,
                evidence: vec!["registry_match".to_string()],
            });
            continue;
        }

        if let Some((_, role)) = protocol_intel
            .address_roles
            .iter()
            .find(|(candidate, _)| candidate == address)
        {
            out.push(ProtocolRoleEntry {
                address: addr_hex(address),
                protocol_name: None,
                identity: ProtocolIdentity::Inferred,
                role: map_intel_role(*role),
                confidence: 0.75,
                evidence: vec![format!("protocol_intelligence_role:{role:?}")],
            });
            continue;
        }

        if let Some((inferred_role, confidence, evidence)) =
            infer_behavioral_role(address, &counterparty_role_map, semantic)
        {
            out.push(ProtocolRoleEntry {
                address: addr_hex(address),
                protocol_name: None,
                identity: ProtocolIdentity::Inferred,
                role: inferred_role,
                confidence,
                evidence,
            });
            continue;
        }

        out.push(ProtocolRoleEntry {
            address: addr_hex(address),
            protocol_name: None,
            identity: ProtocolIdentity::Unknown,
            role: ProtocolRole::Unknown,
            confidence: 0.35,
            evidence: vec!["no_registry_or_behavior_match".to_string()],
        });
    }

    out
}

fn infer_behavioral_role(
    address: &Address,
    counterparty_role_map: &std::collections::HashMap<Address, CounterpartyRole>,
    semantic: &SemanticClassification,
) -> Option<(ProtocolRole, f64, Vec<String>)> {
    let role = counterparty_role_map.get(address)?;
    match role {
        CounterpartyRole::Transformer if !semantic.economic_narrative.route.is_empty() => Some((
            ProtocolRole::Dex,
            0.66,
            vec![
                "counterparty_role:transformer".to_string(),
                "non_empty_route".to_string(),
                "exchange_behavior_signature".to_string(),
            ],
        )),
        CounterpartyRole::Relay if semantic.execution_graph.has_cycle => Some((
            ProtocolRole::Router,
            0.58,
            vec![
                "counterparty_role:relay".to_string(),
                "graph_cycle_detected".to_string(),
            ],
        )),
        CounterpartyRole::Source if semantic.economic_narrative.route.len() >= 2 => Some((
            ProtocolRole::Dex,
            0.56,
            vec![
                "counterparty_role:source".to_string(),
                "multi_leg_route".to_string(),
            ],
        )),
        _ => None,
    }
}

fn map_registry_role(category: ProtocolCategory) -> ProtocolRole {
    match category {
        ProtocolCategory::DexRouter => ProtocolRole::Dex,
        ProtocolCategory::Aggregator => ProtocolRole::Aggregator,
        ProtocolCategory::Bridge => ProtocolRole::Bridge,
        ProtocolCategory::Lending => ProtocolRole::Lending,
        ProtocolCategory::Lst => ProtocolRole::Staking,
        ProtocolCategory::Vault => ProtocolRole::Vault,
        _ => ProtocolRole::Unknown,
    }
}

fn map_intel_role(role: AddressRole) -> ProtocolRole {
    match role {
        AddressRole::DexPool => ProtocolRole::Dex,
        AddressRole::LendingPool => ProtocolRole::Lending,
        AddressRole::Router => ProtocolRole::Router,
        AddressRole::Vault => ProtocolRole::Vault,
        AddressRole::Staking => ProtocolRole::Staking,
        AddressRole::Token | AddressRole::Unknown => ProtocolRole::Unknown,
    }
}
