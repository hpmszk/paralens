#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{I256, U256};

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::scope_tree::ScopeTree;

const PROFIT_THRESHOLD_DENOMINATOR: u64 = 10_000;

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
    let mut primitives = Vec::new();
    let mut next_id = 0u32;
    let leaf_scope_ids: Vec<u32> = scopes
        .edge_to_leaf
        .values()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    for scope_id in leaf_scope_ids {
        let scope = &scopes.scopes[&scope_id];
        if scope.edge_ids.is_empty() {
            continue;
        }

        let mut remaining = scope.edge_ids.clone();
        while let Some(round_trip) = detect_round_trip(next_id, scope_id, scope, &remaining, tvfg) {
            for edge_id in &round_trip.edge_ids {
                remaining.remove(edge_id);
            }
            primitives.push(round_trip);
            next_id += 1;
        }

        if remaining.is_empty() {
            continue;
        }

        primitives.push(classify_edge_set(next_id, scope_id, scope, remaining, tvfg));
        next_id += 1;
    }

    primitives
}

fn classify_edge_set(
    id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> StructuralPrimitive {
    // dbg!(&tvfg,&scope);
    let ordered_edges = ordered_edges_for(&edge_ids, tvfg);
    let participants = participants_for_edges(&ordered_edges, tvfg);
    let lanes = lanes_for_edges(&ordered_edges, tvfg);
    let net_deltas = net_deltas_for_edges(&ordered_edges, &participants, tvfg);
    let is_ordered = ordered_by_execution(&ordered_edges, tvfg);
    let has_mint_or_burn = ordered_edges.iter().any(|edge_id| {
        let edge = &tvfg.edges[*edge_id as usize];
        edge.mint || edge.burn
    });

    if ordered_edges.len() == 1 {
        let edge = &tvfg.edges[ordered_edges[0] as usize];
        return StructuralPrimitive {
            id,
            kind: StructuralPrimitiveKind::LinearFlow,
            scope_id,
            actor: if edge.from != tvfg.mint_source {
                Some(tvfg.nodes[&edge.from].address)
            } else {
                scope.actor_candidates.first().copied()
            },
            participant_nodes: participants,
            lanes,
            edge_ids,
            ordered_edges,
            net_deltas,
            invariants: vec![StructuralInvariant::OrderedByExecutionIndex],
            evidence: scope.evidence.clone(),
            refusal_reasons: Vec::new(),
            residual_reasons: Vec::new(),
        };
    }

    if !is_ordered {
        return refused_primitive(
            id,
            scope_id,
            StructuralPrimitiveKind::Residual,
            scope,
            edge_ids,
            ordered_edges,
            participants,
            lanes,
            net_deltas,
            vec![RefusalReason::InsufficientCausalOrdering],
        );
    }

    if contains_under_repaid_round_trip(&ordered_edges, tvfg) {
        return refused_primitive(
            id,
            scope_id,
            StructuralPrimitiveKind::Residual,
            scope,
            edge_ids,
            ordered_edges,
            participants,
            lanes,
            net_deltas,
            vec![RefusalReason::EdgeClosureFailed],
        );
    }

    if ordered_edges.len() == 2
        && lanes.len() == 2
        && !has_mint_or_burn
        && exchange_leg_closed(&ordered_edges, tvfg)
    {
        return StructuralPrimitive {
            id,
            kind: StructuralPrimitiveKind::ExchangeLeg,
            scope_id,
            actor: scope.actor_candidates.first().copied(),
            participant_nodes: participants,
            lanes,
            edge_ids,
            ordered_edges,
            net_deltas,
            invariants: vec![
                StructuralInvariant::EdgeClosed,
                StructuralInvariant::OrderedByExecutionIndex,
                StructuralInvariant::NoMintOrBurn,
                StructuralInvariant::LaneClosed,
            ],
            evidence: scope.evidence.clone(),
            refusal_reasons: Vec::new(),
            residual_reasons: Vec::new(),
        };
    }

    if !has_mint_or_burn && edge_closed(scope_id, &ordered_edges, &participants, &lanes, tvfg) {
        if lanes.len() < 2 {
            let mut invariants = vec![
                StructuralInvariant::EdgeClosed,
                StructuralInvariant::OrderedByExecutionIndex,
                StructuralInvariant::NoMintOrBurn,
            ];
            if ordered_edges
                .iter()
                .any(|edge_id| tvfg.edges[*edge_id as usize].provenance.origin_uncertain)
            {
                return refused_primitive(
                    id,
                    scope_id,
                    StructuralPrimitiveKind::Residual,
                    scope,
                    edge_ids,
                    ordered_edges,
                    participants,
                    lanes,
                    net_deltas,
                    vec![RefusalReason::OriginUncertain],
                );
            }
            invariants.push(StructuralInvariant::OriginCertain);
            return StructuralPrimitive {
                id,
                kind: StructuralPrimitiveKind::AmbiguousClosedSystem,
                scope_id,
                actor: scope.actor_candidates.first().copied(),
                participant_nodes: participants,
                lanes,
                edge_ids,
                ordered_edges,
                net_deltas,
                invariants,
                evidence: scope.evidence.clone(),
                refusal_reasons: Vec::new(),
                residual_reasons: Vec::new(),
            };
        }

        let first_lane = tvfg.edges[*ordered_edges.first().expect("non-empty") as usize].asset;
        let last_lane = tvfg.edges[*ordered_edges.last().expect("non-empty") as usize].asset;
        let base_kind = if first_lane == last_lane {
            StructuralPrimitiveKind::ClosedCycle
        } else {
            if !intermediate_lane_neutrality(&ordered_edges, &net_deltas, tvfg) {
                return refused_primitive(
                    id,
                    scope_id,
                    StructuralPrimitiveKind::Residual,
                    scope,
                    edge_ids,
                    ordered_edges,
                    participants,
                    lanes,
                    net_deltas,
                    vec![RefusalReason::EdgeClosureFailed],
                );
            }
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
            && is_profitable_closed_cycle(
                &ordered_edges,
                &participants,
                &net_deltas,
                first_lane,
                tvfg,
            ) {
            invariants.push(StructuralInvariant::UniqueProfitBeneficiary);
            invariants.push(StructuralInvariant::SameLaneProfit);
            StructuralPrimitiveKind::ProfitableClosedCycle
        } else {
            base_kind
        };

        if refusals.is_empty() {
            return StructuralPrimitive {
                id,
                kind,
                scope_id,
                actor: scope.actor_candidates.first().copied(),
                participant_nodes: participants,
                lanes,
                edge_ids,
                ordered_edges,
                net_deltas,
                invariants,
                evidence: scope.evidence.clone(),
                refusal_reasons: Vec::new(),
                residual_reasons: Vec::new(),
            };
        }
        return refused_primitive(
            id,
            scope_id,
            StructuralPrimitiveKind::Residual,
            scope,
            edge_ids,
            ordered_edges,
            participants,
            lanes,
            net_deltas,
            refusals,
        );
    }

    refused_primitive(
        id,
        scope_id,
        StructuralPrimitiveKind::Residual,
        scope,
        edge_ids,
        ordered_edges,
        participants,
        lanes,
        net_deltas,
        vec![RefusalReason::EdgeClosureFailed],
    )
}

fn exchange_leg_closed(edge_ids: &[EdgeId], tvfg: &TVFG) -> bool {
    let [first_id, second_id] = edge_ids else {
        return false;
    };
    let first = &tvfg.edges[*first_id as usize];
    let second = &tvfg.edges[*second_id as usize];
    first.asset != second.asset
        && first.from == second.to
        && first.to == second.from
        && first.provenance.execution_index < second.provenance.execution_index
}

fn ordered_edges_for(edge_ids: &BTreeSet<EdgeId>, tvfg: &TVFG) -> Vec<EdgeId> {
    let mut ordered_edges: Vec<EdgeId> = edge_ids.iter().copied().collect();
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
    ordered_edges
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
    ordered_edges: &[EdgeId],
    participants: &BTreeSet<NodeId>,
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
    base_lane: LaneId,
    tvfg: &TVFG,
) -> bool {
    if participants.len() < 3 {
        return false;
    }

    let mut winners = 0usize;
    let mut profit = I256::ZERO;
    for lane_map in net_deltas.values() {
        let base_delta = lane_map.get(&base_lane).copied().unwrap_or(I256::ZERO);
        if base_delta.is_positive() {
            let other_non_zero = lane_map
                .iter()
                .any(|(lane, delta)| *lane != base_lane && !delta.is_zero());
            if !other_non_zero {
                winners += 1;
                profit = base_delta;
            }
        }
    }
    winners == 1 && profit_exceeds_dust_threshold(profit, ordered_edges, tvfg)
}

fn profit_exceeds_dust_threshold(profit: I256, ordered_edges: &[EdgeId], tvfg: &TVFG) -> bool {
    let Some(smallest_amount) = ordered_edges
        .iter()
        .map(|edge_id| {
            I256::try_from(tvfg.edges[*edge_id as usize].amount).expect("amount fits i256")
        })
        .min()
    else {
        return false;
    };
    let one = I256::try_from(U256::from(1)).expect("one fits i256");
    let denominator =
        I256::try_from(U256::from(PROFIT_THRESHOLD_DENOMINATOR)).expect("denominator fits i256");
    let threshold = (smallest_amount / denominator).max(one);
    profit > threshold
}

fn detect_round_trip(
    id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: &BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> Option<StructuralPrimitive> {
    let ordered_edges = ordered_edges_for(edge_ids, tvfg);
    for (borrow_index, borrow_edge_id) in ordered_edges.iter().enumerate() {
        let borrow = &tvfg.edges[*borrow_edge_id as usize];
        for repay_edge_id in &ordered_edges[(borrow_index + 1)..] {
            let repay = &tvfg.edges[*repay_edge_id as usize];
            if borrow.asset != repay.asset {
                continue;
            }
            if borrow.from == repay.to
                && borrow.to == repay.from
                && repay.amount >= borrow.amount
                && !borrow.provenance.origin_uncertain
                && !repay.provenance.origin_uncertain
            {
                let pair_edges = BTreeSet::from([*borrow_edge_id, *repay_edge_id]);
                let ordered_pair = vec![*borrow_edge_id, *repay_edge_id];
                let participant_nodes = [borrow.from, borrow.to]
                    .into_iter()
                    .filter(|node| *node != tvfg.mint_source && *node != tvfg.burn_sink)
                    .collect();
                let lanes = BTreeSet::from([borrow.asset]);
                let net_deltas = net_deltas_for_edges(&ordered_pair, &participant_nodes, tvfg);
                return Some(StructuralPrimitive {
                    id,
                    kind: StructuralPrimitiveKind::RoundTripEnvelope,
                    scope_id,
                    actor: if borrow.to != tvfg.mint_source && borrow.to != tvfg.burn_sink {
                        Some(tvfg.nodes[&borrow.to].address)
                    } else {
                        scope.actor_candidates.first().copied()
                    },
                    participant_nodes,
                    lanes,
                    edge_ids: pair_edges,
                    ordered_edges: ordered_pair,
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

fn contains_under_repaid_round_trip(edge_ids: &[EdgeId], tvfg: &TVFG) -> bool {
    for (borrow_index, borrow_edge_id) in edge_ids.iter().enumerate() {
        let borrow = &tvfg.edges[*borrow_edge_id as usize];
        for repay_edge_id in &edge_ids[(borrow_index + 1)..] {
            let repay = &tvfg.edges[*repay_edge_id as usize];
            if borrow.asset == repay.asset
                && borrow.from == repay.to
                && borrow.to == repay.from
                && repay.amount < borrow.amount
            {
                return true;
            }
        }
    }
    false
}

fn intermediate_lane_neutrality(
    ordered_edges: &[EdgeId],
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
    tvfg: &TVFG,
) -> bool {
    if ordered_edges.len() < 2 {
        return true;
    }
    let first = &tvfg.edges[*ordered_edges.first().expect("non-empty") as usize];
    let last = &tvfg.edges[*ordered_edges.last().expect("non-empty") as usize];
    let terminal_nodes = [first.from, first.to]
        .into_iter()
        .filter(|node| *node == last.from || *node == last.to)
        .filter(|node| *node != tvfg.mint_source && *node != tvfg.burn_sink);

    for actor in terminal_nodes {
        let Some(delta_by_lane) = net_deltas.get(&actor) else {
            continue;
        };
        let actor_neutral_on_intermediates = delta_by_lane
            .iter()
            .all(|(lane, delta)| *lane == first.asset || *lane == last.asset || delta.is_zero());
        if actor_neutral_on_intermediates {
            return true;
        }
    }
    false
}

fn refused_primitive(
    id: u32,
    scope_id: u32,
    kind: StructuralPrimitiveKind,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: BTreeSet<EdgeId>,
    ordered_edges: Vec<EdgeId>,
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
        edge_ids,
        ordered_edges,
        net_deltas,
        invariants: Vec::new(),
        evidence: scope.evidence.clone(),
        refusal_reasons,
        residual_reasons: vec![ResidualReason::UnknownButTraced],
    }
}
