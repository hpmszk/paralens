#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::I256;

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::scope_tree::ScopeTree;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum RefusalReason {
    OriginUncertain,
    SelectorOnlyCalldataInsufficient,
    EventEvidenceMissing,
    BalanceDiffConflict,
    BalanceDiffMissingForFotOrRebasing,
    MissingRegistryEntry,
    MissingAssetRelation,
    MissingPoolRegistry,
    MissingBridgeRegistry,
    MissingFactoryEntry,
    ConflictingEvidence,
    RoleMismatch,
    AssetMapMismatch,
    MultiUserOperationUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,
    ScopeSegmentationAmbiguous,
    EdgeCannotBePartitioned,
    ScopeOverlapInvariantViolation,
    EdgeClosureFailed,
    CounterpartyAmbiguous,
    LegEvidenceIncomplete,
    SlippageOutOfBounds,
    InsufficientCausalOrdering,
    SideCostUnpriced,
    ProfitNotProven,
    CounterpartyOwnershipUnproven,
    GrammarRequiredMotifRefused,
    GrammarRequiredMotifMissing,
    CompositionAmbiguous,
    PriceUnavailable,
    PriceConflict,
    UnpricedQuoteAsset,
    CoverageInvariantViolation,
    InternalError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidualReason {
    UnknownButTraced,
}

pub type StructuralPrimitiveId = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructuralPrimitiveKind {
    LinearFlow,
    ExchangeLeg,
    MultiHopRoute,
    ClosedCycle,
    ProfitableClosedCycle,
    RoundTripEnvelope,
    AmbiguousClosedSystem,
    Residual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructuralInvariant {
    EdgeClosed,
    LaneClosed,
    OrderedByExecutionIndex,
    NoMintOrBurn,
    UniqueProfitBeneficiary,
    SameLaneProfit,
    IntermediateLaneNeutrality,
    NoUnclaimedParticipantEdges,
    OriginCertain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralPrimitive {
    pub id: StructuralPrimitiveId,
    pub kind: StructuralPrimitiveKind,
    pub scope_id: u32,
    pub actor: Option<alloy_primitives::Address>,
    pub participant_nodes: BTreeSet<NodeId>,
    pub lanes: BTreeSet<LaneId>,
    pub edge_ids: BTreeSet<EdgeId>,
    pub ordered_edges: Vec<EdgeId>,
    pub net_deltas: BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
    pub invariants: Vec<StructuralInvariant>,
    pub evidence: Vec<EvidenceRef>,
    pub refusal_reasons: Vec<RefusalReason>,
    pub residual_reasons: Vec<ResidualReason>,
}

#[must_use]
pub fn detect_structural_primitives(tvfg: &TVFG, scopes: &ScopeTree) -> Vec<StructuralPrimitive> {
    dbg!(&tvfg);
    let mut primitives = Vec::new();
    let mut next_id = 0u32;
    let leaf_scope_ids: Vec<u32> = scopes
        .scopes
        .iter()
        .filter_map(|(scope_id, scope)| {
            if scope.children.is_empty() {
                Some(*scope_id)
            } else {
                None
            }
        })
        .collect();

    for scope_id in leaf_scope_ids {
        let scope = &scopes.scopes[&scope_id];
        if scope.edge_ids.is_empty() {
            continue;
        }
        let mut ordered_edges: Vec<EdgeId> = scope.edge_ids.iter().copied().collect();
        ordered_edges.sort_by_key(|edge_id| {
            let edge = &tvfg.edges[*edge_id as usize];
            (
                edge.provenance.execution_index,
                edge.provenance.frame_index.unwrap_or(usize::MAX),
                edge.provenance.log_index.unwrap_or(u32::MAX),
                edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
                edge.id,
            )
        });
        dbg!(&ordered_edges);
        let participants = participants_for_edges(&ordered_edges, tvfg);
        let lanes = lanes_for_edges(&ordered_edges, tvfg);
        let net_deltas = net_deltas_for_edges(&ordered_edges, &participants, tvfg);
        let is_ordered = ordered_by_execution(&ordered_edges, tvfg);
        let has_mint_or_burn = ordered_edges.iter().any(|edge_id| {
            let edge = &tvfg.edges[*edge_id as usize];
            edge.mint || edge.burn
        });

        if ordered_edges.len() == 1 {
            primitives.push(StructuralPrimitive {
                id: next_id,
                kind: StructuralPrimitiveKind::LinearFlow,
                scope_id,
                actor: scope.actor_candidates.first().copied(),
                participant_nodes: participants,
                lanes,
                edge_ids: scope.edge_ids.clone(),
                ordered_edges,
                net_deltas,
                invariants: vec![StructuralInvariant::OrderedByExecutionIndex],
                evidence: scope.evidence.clone(),
                refusal_reasons: Vec::new(),
                residual_reasons: Vec::new(),
            });
            next_id += 1;
            continue;
        }

        if !is_ordered {
            primitives.push(refused_primitive(
                next_id,
                scope_id,
                StructuralPrimitiveKind::Residual,
                scope,
                participants,
                lanes,
                net_deltas,
                vec![RefusalReason::InsufficientCausalOrdering],
            ));
            next_id += 1;
            continue;
        }

        if lanes.len() == 2
            && !has_mint_or_burn
            && edge_closed(scope_id, &ordered_edges, &participants, &lanes, tvfg)
        {
            primitives.push(StructuralPrimitive {
                id: next_id,
                kind: StructuralPrimitiveKind::ExchangeLeg,
                scope_id,
                actor: scope.actor_candidates.first().copied(),
                participant_nodes: participants.clone(),
                lanes: lanes.clone(),
                edge_ids: scope.edge_ids.clone(),
                ordered_edges: ordered_edges.clone(),
                net_deltas: net_deltas.clone(),
                invariants: vec![
                    StructuralInvariant::EdgeClosed,
                    StructuralInvariant::OrderedByExecutionIndex,
                    StructuralInvariant::NoMintOrBurn,
                    StructuralInvariant::LaneClosed,
                ],
                evidence: scope.evidence.clone(),
                refusal_reasons: Vec::new(),
                residual_reasons: Vec::new(),
            });
            next_id += 1;
            continue;
        }

        if !has_mint_or_burn && edge_closed(scope_id, &ordered_edges, &participants, &lanes, tvfg) {
            let first_lane = tvfg.edges[*ordered_edges.first().expect("non-empty") as usize].asset;
            let last_lane = tvfg.edges[*ordered_edges.last().expect("non-empty") as usize].asset;
            let base_kind = if first_lane == last_lane {
                StructuralPrimitiveKind::ClosedCycle
            } else {
                StructuralPrimitiveKind::MultiHopRoute
            };

            let mut refusals = Vec::new();
            let mut invariants = vec![
                StructuralInvariant::EdgeClosed,
                StructuralInvariant::OrderedByExecutionIndex,
                StructuralInvariant::NoMintOrBurn,
                StructuralInvariant::IntermediateLaneNeutrality,
            ];
            if ordered_edges
                .iter()
                .any(|edge_id| tvfg.edges[*edge_id as usize].provenance.origin_uncertain)
            {
                refusals.push(RefusalReason::OriginUncertain);
            } else {
                invariants.push(StructuralInvariant::OriginCertain);
            }

            let kind = if refusals.is_empty()
                && base_kind == StructuralPrimitiveKind::ClosedCycle
                && is_profitable_closed_cycle(&net_deltas, &lanes)
            {
                invariants.push(StructuralInvariant::UniqueProfitBeneficiary);
                invariants.push(StructuralInvariant::SameLaneProfit);
                StructuralPrimitiveKind::ProfitableClosedCycle
            } else {
                base_kind
            };

            if refusals.is_empty() {
                primitives.push(StructuralPrimitive {
                    id: next_id,
                    kind,
                    scope_id,
                    actor: scope.actor_candidates.first().copied(),
                    participant_nodes: participants.clone(),
                    lanes: lanes.clone(),
                    edge_ids: scope.edge_ids.clone(),
                    ordered_edges: ordered_edges.clone(),
                    net_deltas: net_deltas.clone(),
                    invariants,
                    evidence: scope.evidence.clone(),
                    refusal_reasons: Vec::new(),
                    residual_reasons: Vec::new(),
                });
                next_id += 1;
                continue;
            }
            primitives.push(refused_primitive(
                next_id,
                scope_id,
                StructuralPrimitiveKind::Residual,
                scope,
                participants.clone(),
                lanes.clone(),
                net_deltas.clone(),
                refusals,
            ));
            next_id += 1;
            continue;
        }

        if let Some(round_trip) = detect_round_trip(next_id, scope_id, scope, &ordered_edges, tvfg)
        {
            primitives.push(round_trip);
            next_id += 1;
            continue;
        }

        primitives.push(refused_primitive(
            next_id,
            scope_id,
            StructuralPrimitiveKind::Residual,
            scope,
            participants,
            lanes,
            net_deltas,
            vec![RefusalReason::EdgeClosureFailed],
        ));
        next_id += 1;
    }

    primitives
}

fn participants_for_edges(edge_ids: &[EdgeId], tvfg: &TVFG) -> BTreeSet<NodeId> {
    let mut participants = BTreeSet::new();
    for edge_id in edge_ids {
        let edge = &tvfg.edges[*edge_id as usize];
        if edge.from != tvfg.mint_source {
            participants.insert(edge.from);
        }
        if edge.to != tvfg.burn_sink {
            participants.insert(edge.to);
        }
    }
    participants
}

fn lanes_for_edges(edge_ids: &[EdgeId], tvfg: &TVFG) -> BTreeSet<LaneId> {
    edge_ids
        .iter()
        .map(|edge_id| tvfg.edges[*edge_id as usize].asset)
        .collect()
}

fn net_deltas_for_edges(
    edge_ids: &[EdgeId],
    participants: &BTreeSet<NodeId>,
    tvfg: &TVFG,
) -> BTreeMap<NodeId, BTreeMap<LaneId, I256>> {
    let mut deltas: BTreeMap<NodeId, BTreeMap<LaneId, I256>> = BTreeMap::new();
    for participant in participants {
        deltas.insert(*participant, BTreeMap::new());
    }
    for edge_id in edge_ids {
        let edge = &tvfg.edges[*edge_id as usize];
        let signed = I256::try_from(edge.amount).expect("amount fits i256");
        if participants.contains(&edge.from) {
            let by_lane = deltas.get_mut(&edge.from).expect("participant exists");
            let current = by_lane.get(&edge.asset).copied().unwrap_or(I256::ZERO);
            by_lane.insert(edge.asset, current - signed);
        }
        if participants.contains(&edge.to) {
            let by_lane = deltas.get_mut(&edge.to).expect("participant exists");
            let current = by_lane.get(&edge.asset).copied().unwrap_or(I256::ZERO);
            by_lane.insert(edge.asset, current + signed);
        }
    }
    deltas
}

fn ordered_by_execution(edge_ids: &[EdgeId], tvfg: &TVFG) -> bool {
    edge_ids.windows(2).all(|window| {
        let lhs = &tvfg.edges[window[0] as usize];
        let rhs = &tvfg.edges[window[1] as usize];
        lhs.provenance.execution_index < rhs.provenance.execution_index
    })
}

fn edge_closed(
    scope_id: u32,
    edge_ids: &[EdgeId],
    participants: &BTreeSet<NodeId>,
    lanes: &BTreeSet<LaneId>,
    tvfg: &TVFG,
) -> bool {
    let scope_edges: BTreeSet<EdgeId> = edge_ids.iter().copied().collect();
    let _ = scope_id;
    for edge in &tvfg.edges {
        let touches_lane = lanes.contains(&edge.asset);
        let touches_participant =
            participants.contains(&edge.from) || participants.contains(&edge.to);
        if touches_lane && touches_participant && !scope_edges.contains(&edge.id) {
            return false;
        }
    }
    true
}

fn is_profitable_closed_cycle(
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
    lanes: &BTreeSet<LaneId>,
) -> bool {
    let Some(base_lane) = lanes.iter().next().copied() else {
        return false;
    };
    let mut winners = 0usize;
    for lane_map in net_deltas.values() {
        let base_delta = lane_map.get(&base_lane).copied().unwrap_or(I256::ZERO);
        if base_delta.is_positive() {
            let other_non_zero = lane_map
                .iter()
                .any(|(lane, delta)| *lane != base_lane && !delta.is_zero());
            if other_non_zero {
                return false;
            }
            winners += 1;
        }
    }
    winners == 1
}

fn detect_round_trip(
    id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    ordered_edges: &[EdgeId],
    tvfg: &TVFG,
) -> Option<StructuralPrimitive> {
    for (borrow_index, borrow_edge_id) in ordered_edges.iter().enumerate() {
        let borrow = &tvfg.edges[*borrow_edge_id as usize];
        for repay_edge_id in &ordered_edges[(borrow_index + 1)..] {
            let repay = &tvfg.edges[*repay_edge_id as usize];
            if borrow.asset != repay.asset {
                continue;
            }
            if borrow.from == repay.to && borrow.to == repay.from && repay.amount >= borrow.amount {
                let participant_nodes = BTreeSet::from([borrow.from, borrow.to]);
                let lanes = BTreeSet::from([borrow.asset]);
                let net_deltas = net_deltas_for_edges(ordered_edges, &participant_nodes, tvfg);
                return Some(StructuralPrimitive {
                    id,
                    kind: StructuralPrimitiveKind::RoundTripEnvelope,
                    scope_id,
                    actor: scope.actor_candidates.first().copied(),
                    participant_nodes,
                    lanes,
                    edge_ids: scope.edge_ids.clone(),
                    ordered_edges: ordered_edges.to_vec(),
                    net_deltas,
                    invariants: vec![
                        StructuralInvariant::OrderedByExecutionIndex,
                        StructuralInvariant::EdgeClosed,
                    ],
                    evidence: scope.evidence.clone(),
                    refusal_reasons: Vec::new(),
                    residual_reasons: Vec::new(),
                });
            }
        }
    }
    None
}

fn refused_primitive(
    id: u32,
    scope_id: u32,
    kind: StructuralPrimitiveKind,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    participant_nodes: BTreeSet<NodeId>,
    lanes: BTreeSet<LaneId>,
    net_deltas: BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
    refusal_reasons: Vec<RefusalReason>,
) -> StructuralPrimitive {
    StructuralPrimitive {
        id,
        kind,
        scope_id,
        actor: scope.actor_candidates.first().copied(),
        participant_nodes,
        lanes,
        edge_ids: scope.edge_ids.clone(),
        ordered_edges: scope.edge_ids.iter().copied().collect(),
        net_deltas,
        invariants: Vec::new(),
        evidence: scope.evidence.clone(),
        refusal_reasons,
        residual_reasons: vec![ResidualReason::UnknownButTraced],
    }
}
