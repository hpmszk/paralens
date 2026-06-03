#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use alloy_primitives::Address;

use crate::l1_evidence::Evidence;
use crate::l2_ledger::tvfg::TVFG;
use crate::l3_structure::attribution::{attribution_context_from_evidence, AttributionContext};
use crate::l3_structure::primitives::{
    detect_structural_primitives, lanes_for_edges, net_deltas_for_edges, ordered_edges_for,
    participants_for_edges, scope_id_for_edges, StructuralInvariant, StructuralPrimitive,
    StructuralPrimitiveKind,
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
    rank_scope_actor_candidates(&mut scopes, &attribution);
    let mut primitives = detect_structural_primitives(tvfg, &scopes);
    let mut next_id = primitives
        .iter()
        .map(|primitive| primitive.id)
        .max()
        .map_or(0, |id| id.saturating_add(1));
    route_synthesis::synthesize_actor_swap_routes(&mut primitives, &mut next_id, tvfg, &scopes);
    synthesize_fee_redirect_primitives(
        evidence,
        tvfg,
        &scopes,
        &attribution,
        &mut primitives,
        &mut next_id,
    );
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

fn synthesize_fee_redirect_primitives(
    evidence: &Evidence,
    tvfg: &TVFG,
    scopes: &ScopeTree,
    attribution: &AttributionContext,
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
) {
    let Some(tx_to) = evidence.tx.to else {
        return;
    };
    let reentrant_emitters: BTreeSet<Address> = evidence
        .frames
        .iter()
        .filter(|frame| frame.to == Some(tx_to))
        .filter(|frame| frame.from != attribution.tx_signer)
        .map(|frame| frame.from)
        .filter(|emitter| {
            evidence
                .non_value_events
                .iter()
                .any(|event| event.emitter == *emitter)
        })
        .collect();
    if reentrant_emitters.is_empty() {
        return;
    }

    for scope in scopes.scopes.values() {
        if scope.edge_ids.len() < 3
            || primitives.iter().any(|primitive| {
                primitive.kind == StructuralPrimitiveKind::FeeRedirect
                    && primitive.edge_ids == scope.edge_ids
            })
        {
            continue;
        }
        let has_reentrant_participant = scope.edge_ids.iter().any(|edge_id| {
            let edge = &tvfg.edges[*edge_id as usize];
            let from = tvfg.nodes[&edge.from].address;
            let to = tvfg.nodes[&edge.to].address;
            reentrant_emitters.contains(&from) || reentrant_emitters.contains(&to)
        });
        if !has_reentrant_participant {
            continue;
        }
        let ordered_edges = ordered_edges_for(&scope.edge_ids, tvfg);
        let participants = participants_for_edges(&ordered_edges, tvfg);
        let lanes = lanes_for_edges(&ordered_edges, tvfg);
        if lanes.len() < 2 {
            continue;
        }
        let net_deltas = net_deltas_for_edges(&ordered_edges, &participants, tvfg);
        let edge_list: Vec<_> = scope.edge_ids.iter().copied().collect();
        primitives.push(StructuralPrimitive {
            id: *next_id,
            kind: StructuralPrimitiveKind::FeeRedirect,
            scope_id: scope_id_for_edges(&edge_list, scopes, scope.id),
            actor: Some(attribution.tx_signer),
            participant_nodes: participants,
            lanes,
            edge_ids: scope.edge_ids.clone(),
            ordered_edges,
            net_deltas,
            invariants: vec![
                StructuralInvariant::OrderedByExecutionIndex,
                StructuralInvariant::NoMintOrBurn,
            ],
            evidence: scope.evidence.clone(),
            refusal_reasons: Vec::new(),
            residual_reasons: Vec::new(),
        });
        *next_id = next_id.saturating_add(1);
    }
}

fn rank_scope_actor_candidates(scopes: &mut ScopeTree, attribution: &AttributionContext) {
    let Some(authority) = attribution
        .authority_subject
        .or(Some(attribution.tx_signer))
    else {
        return;
    };
    for scope in scopes.scopes.values_mut() {
        if let Some(index) = scope
            .actor_candidates
            .iter()
            .position(|candidate| *candidate == authority)
        {
            let actor = scope.actor_candidates.remove(index);
            scope.actor_candidates.insert(0, actor);
        }
    }
}
