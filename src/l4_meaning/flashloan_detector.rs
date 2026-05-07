//! Example L4 detector: upgrade a structural round trip to a proven flash loan.

use alloy_primitives::Address;

use crate::l2_ledger::tvfg::{EdgeId, TVFG};
use crate::l3_structure::{StructuralPrimitive, StructuralPrimitiveKind};
use crate::reconstruction::attribution::AttributedLog;
use crate::registry::{
    ContractRole, RegistryConfidence, RegistryEvidenceRef, RegistryMatchKind, RegistryResolver,
    RegistrySourceKind,
};

/// Minimal motif kind used by the registry integration example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MotifKind {
    FlashLoan,
}

/// Minimal motif status used by the registry integration example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MotifStatus {
    Proven,
}

/// Minimal motif emitted by this example detector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Motif {
    pub kind: MotifKind,
    pub status: MotifStatus,
    pub provider: Address,
    pub borrower: Option<Address>,
    pub input_edges: Vec<EdgeId>,
    pub registry_evidence: Vec<RegistryEvidenceRef>,
}

/// Upgrade an L3 `RoundTripEnvelope` to a proven `FlashLoan` when registry
/// evidence proves the provider role and a matching flash-loan event.
#[must_use]
pub fn upgrade_to_flash_loan(
    round_trip: &StructuralPrimitive,
    tvfg: &TVFG,
    logs: &[AttributedLog],
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block_number: u64,
) -> Option<Motif> {
    if round_trip.kind != StructuralPrimitiveKind::RoundTripEnvelope {
        return None;
    }

    let first_edge_id = *round_trip.ordered_edges.first()?;
    let first_edge = tvfg.edges.get(first_edge_id as usize)?;
    let provider = tvfg.nodes.get(&first_edge.from)?.address;

    let mut registry_evidence = resolver.resolve_contract(chain_id, provider, block_number);
    let provider_is_registered = registry_evidence.iter().any(|evidence| {
        matches!(evidence.matched_on, RegistryMatchKind::ContractAddress)
            && evidence.confidence == RegistryConfidence::High
    });
    if !provider_is_registered {
        return None;
    }

    let has_flash_loan_event = logs.iter().any(|log| {
        if log.address != provider {
            return false;
        }
        let event_evidence = resolver.resolve_event(chain_id, log, block_number);
        let matched = event_evidence.iter().any(|evidence| {
            matches!(
                evidence.matched_on,
                RegistryMatchKind::EventTopicAndEmitterRole {
                    role: ContractRole::Vault | ContractRole::LendingPool | ContractRole::Pool
                }
            )
        });
        if matched {
            registry_evidence.extend(event_evidence);
        }
        matched
    });

    if !has_flash_loan_event {
        return None;
    }

    registry_evidence.sort();
    registry_evidence.dedup();
    registry_evidence.retain(|evidence| evidence.source != RegistrySourceKind::Inferred);

    Some(Motif {
        kind: MotifKind::FlashLoan,
        status: MotifStatus::Proven,
        provider,
        borrower: round_trip.actor,
        input_edges: round_trip.ordered_edges.clone(),
        registry_evidence,
    })
}
