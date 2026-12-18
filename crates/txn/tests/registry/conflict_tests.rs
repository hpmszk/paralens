use paralens_txn::registry::{
    detect_conflicts, AnnotationTarget, ConflictKind, ContractEntry, ContractRole,
    RegistryConfidence, RegistryEvidenceRef, RegistryMatchKind, RegistrySourceKind,
};

use crate::common::{addr, sample_snapshot};

#[test]
fn detects_protocol_mismatch() {
    let mut snapshot = sample_snapshot();
    snapshot.contracts.push(ContractEntry {
        id: 8,
        chain_id: 1,
        address: addr(0xba),
        protocol: "aave_v3".to_string(),
        version: None,
        role: ContractRole::LendingPool,
        valid_from_block: 0,
        valid_to_block: None,
        source: RegistrySourceKind::Curated,
        confidence: RegistryConfidence::High,
        source_url: None,
        source_note: None,
    });
    let evidence = vec![evidence(1), evidence(8)];

    let conflicts = detect_conflicts(AnnotationTarget::Address(addr(0xba)), &evidence, &snapshot);

    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, ConflictKind::ProtocolMismatch);
}

#[test]
fn detects_role_mismatch_for_same_protocol() {
    let mut snapshot = sample_snapshot();
    snapshot.contracts.push(ContractEntry {
        id: 8,
        chain_id: 1,
        address: addr(0xba),
        protocol: "balancer_v2".to_string(),
        version: None,
        role: ContractRole::Pool,
        valid_from_block: 0,
        valid_to_block: None,
        source: RegistrySourceKind::Curated,
        confidence: RegistryConfidence::High,
        source_url: None,
        source_note: None,
    });
    let evidence = vec![evidence(1), evidence(8)];

    let conflicts = detect_conflicts(AnnotationTarget::Address(addr(0xba)), &evidence, &snapshot);

    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, ConflictKind::RoleMismatch);
}

fn evidence(entry: u32) -> RegistryEvidenceRef {
    RegistryEvidenceRef {
        entry,
        matched_on: RegistryMatchKind::ContractAddress,
        source: RegistrySourceKind::Curated,
        confidence: RegistryConfidence::High,
        valid_at: 50,
    }
}
