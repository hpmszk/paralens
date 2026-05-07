//! Registry evidence conflict detection.

use crate::registry::resolver::{protocol_for_evidence, role_for_evidence, version_for_evidence};
use crate::registry::types::{
    AnnotationTarget, ConflictKind, RegistryConflict, RegistryEvidenceRef, RegistrySnapshot,
};

/// Detect pairwise conflicts among evidence refs for a single annotation target.
#[must_use]
pub fn detect_conflicts(
    target: AnnotationTarget,
    evidence_list: &[RegistryEvidenceRef],
    snapshot: &RegistrySnapshot,
) -> Vec<RegistryConflict> {
    let mut conflicts = Vec::new();

    for (left_index, left) in evidence_list.iter().enumerate() {
        for right in &evidence_list[(left_index + 1)..] {
            if let (Some(a_protocol), Some(b_protocol)) = (
                protocol_for_evidence(snapshot, left),
                protocol_for_evidence(snapshot, right),
            ) {
                if a_protocol != b_protocol {
                    conflicts.push(conflict(
                        target.clone(),
                        left,
                        right,
                        ConflictKind::ProtocolMismatch,
                    ));
                    continue;
                }
            }

            if let (Some(a_role), Some(b_role)) = (
                role_for_evidence(snapshot, left),
                role_for_evidence(snapshot, right),
            ) {
                if a_role != b_role {
                    conflicts.push(conflict(
                        target.clone(),
                        left,
                        right,
                        ConflictKind::RoleMismatch,
                    ));
                    continue;
                }
            }

            if let (Some(a_version), Some(b_version)) = (
                version_for_evidence(snapshot, left),
                version_for_evidence(snapshot, right),
            ) {
                if a_version != b_version {
                    conflicts.push(conflict(
                        target.clone(),
                        left,
                        right,
                        ConflictKind::VersionMismatch,
                    ));
                }
            }
        }
    }

    conflicts.sort();
    conflicts.dedup();
    conflicts
}

fn conflict(
    target: AnnotationTarget,
    a: &RegistryEvidenceRef,
    b: &RegistryEvidenceRef,
    kind: ConflictKind,
) -> RegistryConflict {
    RegistryConflict {
        target,
        a: a.clone(),
        b: b.clone(),
        kind,
    }
}
