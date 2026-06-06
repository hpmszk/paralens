#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use crate::l1_evidence::Evidence;
use alloy_primitives::Address;

use crate::l2_ledger::tvfg::TVFG;
use crate::l3_structure::attribution::{attribution_context_from_evidence, AttributionContext};
use crate::l3_structure::primitives::{
    detect_structural_primitives, StructuralPrimitive, StructuralPrimitiveKind,
};
use crate::l3_structure::route_synthesis;
use crate::l3_structure::scope_tree::{build_scope_tree, ScopeKind, ScopeTree};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum L3UnsupportedReason {
    MultiUserOperationUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,
    AAEntryPointUnregistered,
    BridgeRemoteEvidenceRequired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L3StructuralQuality {
    pub origin_uncertainty_present: bool,
    pub structural_coverage_numerator: usize,
    pub structural_coverage_denominator: usize,
    pub unsupported_reasons: BTreeSet<L3UnsupportedReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L3Structure {
    pub attribution: AttributionContext,
    pub scopes: ScopeTree,
    pub primitives: Vec<StructuralPrimitive>,
    pub non_value_events: Vec<crate::l1_evidence::OpaqueNonValueEvent>,
    pub quality: L3StructuralQuality,
}

#[must_use]
pub fn build_l3_structure(evidence: &Evidence, tvfg: &TVFG) -> L3Structure {
    let attribution = attribution_context_from_evidence(evidence);
    let mut scopes = build_scope_tree(tvfg);
    rank_scope_actor_candidates(&mut scopes, tvfg, &attribution);
    let mut primitives = detect_structural_primitives(tvfg, &scopes);
    let mut next_id = primitives
        .iter()
        .map(|primitive| primitive.id)
        .max()
        .map_or(0, |id| id.saturating_add(1));
    route_synthesis::synthesize_actor_swap_routes(&mut primitives, &mut next_id, tvfg, &scopes);
    for primitive in &primitives {
        if primitive.kind == StructuralPrimitiveKind::Residual {
            continue;
        }
        if let Some(scope) = scopes.scopes.get_mut(&primitive.scope_id) {
            if let ScopeKind::ClosedValueSystem { primitive: slot } = &mut scope.kind {
                if slot.is_none() {
                    *slot = Some(primitive.id);
                }
            }
        }
    }
    let covered_edges: BTreeSet<u32> = scopes.edge_to_leaf.keys().copied().collect();
    let origin_uncertainty_present = tvfg
        .edges
        .iter()
        .any(|edge| edge.provenance.origin_uncertain);
    L3Structure {
        attribution,
        scopes,
        primitives,
        non_value_events: evidence.non_value_events.clone(),
        quality: L3StructuralQuality {
            origin_uncertainty_present,
            structural_coverage_numerator: covered_edges.len(),
            structural_coverage_denominator: tvfg.edges.len(),
            unsupported_reasons: BTreeSet::new(),
        },
    }
}

/// Rank actor candidates with structural invariants.
///
/// The primary ranking preserves the existing authority/signer-first heuristic
/// which works well for most transactions. On top of that, a defensive
/// invariant ensures that addresses with **zero net delta across all lanes**
/// (pure relays, V4 hooks, pass-through mechanisms) are always demoted below
/// any candidate with actual economic change.
///
/// This prevents hook/relay addresses from winning actor election when they
/// appear as flow initiators across multiple legs (the V4 hook bug).
fn rank_scope_actor_candidates(
    scopes: &mut ScopeTree,
    tvfg: &TVFG,
    attribution: &AttributionContext,
) {
    let authority = attribution
        .authority_subject
        .unwrap_or(attribution.tx_signer);

    for scope in scopes.scopes.values_mut() {
        // First: apply the existing authority boost (move signer/authority to front)
        if let Some(index) = scope
            .actor_candidates
            .iter()
            .position(|candidate| *candidate == authority)
        {
            let actor = scope.actor_candidates.remove(index);
            scope.actor_candidates.insert(0, actor);
        }

        // Second: defensive invariant — demote zero-net-delta candidates to the end.
        // Stable partition preserves the authority-boosted order within each group.
        let has_nonzero_delta = |addr: &Address| -> bool {
            tvfg.by_address
                .get(addr)
                .and_then(|id| tvfg.nodes.get(id))
                .is_some_and(|n| !n.delta.is_empty())
        };

        // Partition: candidates with deltas first, zero-delta candidates last
        let mut with_deltas = Vec::new();
        let mut without_deltas = Vec::new();
        for candidate in scope.actor_candidates.drain(..) {
            if has_nonzero_delta(&candidate) {
                with_deltas.push(candidate);
            } else {
                without_deltas.push(candidate);
            }
        }
        scope.actor_candidates = with_deltas;
        scope.actor_candidates.extend(without_deltas);
    }
}
