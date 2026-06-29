#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{I256, U256};

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::asset_lane_id;
use crate::l2_ledger::tvfg::{AssetKind, EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::scope_tree::ScopeTree;
use crate::reconstruction::movements::v4::CANONICAL_WETH_MAINNET;
use crate::reconstruction::AssetId;

const PROFIT_THRESHOLD_DENOMINATOR: u64 = 10_000;

/// Check if two lane IDs are equivalent for cycle closure purposes.
///
/// Currently only NativeEth ↔ Erc20(WETH) on Ethereum mainnet is a true 1:1
/// contractual equivalence. All other asset pairs (stETH/ETH, USDC/USDT, etc.)
/// are NOT equivalent — they have different risk profiles and price deviations.
pub(crate) fn lanes_equivalent(a: LaneId, b: LaneId) -> bool {
    if a == b {
        return true;
    }
    // Mainnet (chain_id=1) ETH/WETH equivalence
    let native_lane = asset_lane_id(1, &AssetId::NativeEth);
    let weth_lane = asset_lane_id(1, &AssetId::Erc20(CANONICAL_WETH_MAINNET));
    (a == native_lane && b == weth_lane) || (a == weth_lane && b == native_lane)
}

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
    TransactionRoute,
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
    detect_structural_primitives_with_passive(tvfg, scopes, &BTreeSet::new())
}

/// Like [`detect_structural_primitives`], but with a set of nodes known to be
/// passive infrastructure (pools, fee collectors, wrappers, vaults). The passive
/// set lets [`upgrade_multi_lane_route_to_profitable_cycle`] distinguish a
/// flash-swap arbitrage (cross-asset output is a pure pool-to-pool passthrough)
/// from a fee-earning conduit swap (cross-asset output is delivered to an
/// economic end-user). With an empty set the behaviour is identical to the
/// registry-free path.
#[must_use]
pub fn detect_structural_primitives_with_passive(
    tvfg: &TVFG,
    scopes: &ScopeTree,
    passive_nodes: &BTreeSet<NodeId>,
) -> Vec<StructuralPrimitive> {
    let mut primitives = Vec::new();
    let mut next_id = 0u32;
    let mut globally_claimed_edges = BTreeSet::new();
    if let Some(root_scope) = scopes.scopes.get(&scopes.root) {
        let root_edge_ids: BTreeSet<EdgeId> = scopes.edge_to_leaf.keys().copied().collect();
        if let Some(decomposed) = decompose_cross_asset_closed_system(
            next_id,
            root_scope.id,
            root_scope,
            &root_edge_ids,
            tvfg,
            scopes,
            false,
        ) {
            for primitive in &decomposed {
                globally_claimed_edges.extend(primitive.edge_ids.iter().copied());
            }
            next_id = next_id.saturating_add(decomposed.len() as u32);
            primitives.extend(decomposed);
        } else if let Some(decomposed) = decompose_consecutive_exchange_legs(
            next_id,
            root_scope.id,
            root_scope,
            &root_edge_ids,
            tvfg,
            scopes,
            false,
        ) {
            for primitive in &decomposed {
                globally_claimed_edges.extend(primitive.edge_ids.iter().copied());
            }
            next_id = next_id.saturating_add(decomposed.len() as u32);
            primitives.extend(decomposed);
        }
    }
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

        let mut remaining: BTreeSet<EdgeId> = scope
            .edge_ids
            .difference(&globally_claimed_edges)
            .copied()
            .collect();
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

        if let Some(decomposed) = decompose_cross_asset_closed_system(
            next_id, scope_id, scope, &remaining, tvfg, scopes, true,
        ) {
            next_id = next_id.saturating_add(decomposed.len() as u32);
            primitives.extend(decomposed);
            continue;
        }

        if let Some(decomposed) = decompose_consecutive_exchange_legs(
            next_id, scope_id, scope, &remaining, tvfg, scopes, true,
        ) {
            next_id = next_id.saturating_add(decomposed.len() as u32);
            primitives.extend(decomposed);
            continue;
        }

        primitives.push(classify_edge_set(next_id, scope_id, scope, remaining, tvfg));
        next_id += 1;
    }

    merge_cross_scope_ambiguous_closed_systems(&mut primitives, &mut next_id, tvfg, scopes);
    upgrade_profitable_routes(&mut primitives, tvfg, passive_nodes);
    build_transaction_routes(&mut primitives, &mut next_id, tvfg, scopes);
    assemble_routes_from_exchange_legs(&mut primitives, &mut next_id, tvfg, scopes);
    primitives
}

fn upgrade_profitable_routes(
    primitives: &mut Vec<StructuralPrimitive>,
    tvfg: &TVFG,
    passive_nodes: &BTreeSet<NodeId>,
) {
    for primitive in primitives.iter_mut() {
        if primitive.kind != StructuralPrimitiveKind::MultiHopRoute {
            continue;
        }
        let ordered_edges = primitive.ordered_edges.clone();
        if let Some(upgraded) = upgrade_multi_lane_route_to_profitable_cycle(
            primitive,
            &ordered_edges,
            tvfg,
            passive_nodes,
        ) {
            *primitive = upgraded;
        }
    }
}

fn build_transaction_routes(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    let fragment_indices: Vec<usize> = primitives
        .iter()
        .enumerate()
        .filter(|(_, primitive)| {
            matches!(
                primitive.kind,
                StructuralPrimitiveKind::AmbiguousClosedSystem
                    | StructuralPrimitiveKind::LinearFlow
                    | StructuralPrimitiveKind::ExchangeLeg
                    | StructuralPrimitiveKind::MultiHopRoute
                    | StructuralPrimitiveKind::ClosedCycle
                    | StructuralPrimitiveKind::ProfitableClosedCycle
            ) && is_swap_route_fragment(primitive, tvfg)
        })
        .map(|(index, _)| index)
        .collect();
    if fragment_indices.len() < 2 {
        return;
    }

    let mut adjacency = BTreeMap::<usize, BTreeSet<usize>>::new();
    for left_pos in 0..fragment_indices.len() {
        for right_pos in (left_pos + 1)..fragment_indices.len() {
            let left_index = fragment_indices[left_pos];
            let right_index = fragment_indices[right_pos];
            let left = &primitives[left_index];
            let right = &primitives[right_index];
            if transaction_route_fragments_connect(left, right, tvfg)
                || transaction_route_fragments_connect(right, left, tvfg)
            {
                adjacency.entry(left_index).or_default().insert(right_index);
                adjacency.entry(right_index).or_default().insert(left_index);
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut routes = Vec::new();
    for index in fragment_indices {
        if !seen.insert(index) {
            continue;
        }
        let mut stack = vec![index];
        let mut component = Vec::new();
        while let Some(current) = stack.pop() {
            component.push(current);
            if let Some(neighbors) = adjacency.get(&current) {
                for neighbor in neighbors {
                    if seen.insert(*neighbor) {
                        stack.push(*neighbor);
                    }
                }
            }
        }
        if component.len() < 2 {
            continue;
        }
        let edge_ids: BTreeSet<EdgeId> = component
            .iter()
            .flat_map(|primitive_index| primitives[*primitive_index].edge_ids.iter().copied())
            .collect();
        if edge_ids.len() < 3
            || primitives.iter().any(|primitive| {
                primitive.edge_ids == edge_ids && is_route_like_kind(primitive.kind)
            })
        {
            continue;
        }
        let ordered_edges = ordered_edges_for(&edge_ids, tvfg);
        if lanes_for_edges(&ordered_edges, tvfg).len() < 2 {
            continue;
        }
        let fallback_scope = primitives[component[0]].scope_id;
        let edge_list: Vec<EdgeId> = edge_ids.iter().copied().collect();
        let scope_id = scope_id_for_edges(&edge_list, scopes, fallback_scope);
        let Some(scope) = scopes.scopes.get(&scope_id) else {
            continue;
        };
        if let Some(route) =
            build_transaction_route_primitive(*next_id, scope_id, scope, edge_ids, tvfg)
        {
            *next_id = next_id.saturating_add(1);
            routes.push(route);
        }
    }
    primitives.extend(routes);
}

fn assemble_routes_from_exchange_legs(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    let leg_indices: Vec<usize> = primitives
        .iter()
        .enumerate()
        .filter(|(_, primitive)| primitive.kind == StructuralPrimitiveKind::ExchangeLeg)
        .map(|(index, _)| index)
        .collect();
    if leg_indices.len() < 2 {
        return;
    }

    let mut consumed = BTreeSet::new();
    for &start in &leg_indices {
        if consumed.contains(&start) {
            continue;
        }
        let mut chain = vec![start];
        consumed.insert(start);
        loop {
            let Some(&last_index) = chain.last() else {
                break;
            };
            let Some(next_index) = leg_indices.iter().copied().find(|index| {
                !consumed.contains(index)
                    && route_exchange_legs_connect(
                        &primitives[last_index],
                        &primitives[*index],
                        tvfg,
                    )
            }) else {
                break;
            };
            consumed.insert(next_index);
            chain.push(next_index);
        }
        if chain.len() < 2 {
            continue;
        }
        let edge_ids: BTreeSet<EdgeId> = chain
            .iter()
            .flat_map(|index| primitives[*index].edge_ids.iter().copied())
            .collect();
        if edge_ids.len() < 3
            || primitives.iter().any(|primitive| {
                primitive.edge_ids == edge_ids && is_route_like_kind(primitive.kind)
            })
        {
            continue;
        }
        let ordered_edges = ordered_edges_for(&edge_ids, tvfg);
        if lanes_for_edges(&ordered_edges, tvfg).len() < 2 {
            continue;
        }
        let fallback_scope = primitives[chain[0]].scope_id;
        let edge_list: Vec<EdgeId> = edge_ids.iter().copied().collect();
        let scope_id = scope_id_for_edges(&edge_list, scopes, fallback_scope);
        let Some(scope) = scopes.scopes.get(&scope_id) else {
            continue;
        };
        if let Some(route) =
            build_transaction_route_primitive(*next_id, scope_id, scope, edge_ids, tvfg)
        {
            *next_id = next_id.saturating_add(1);
            primitives.push(route);
        }
    }
}

fn route_exchange_legs_connect(
    left: &StructuralPrimitive,
    right: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    let (Some(left_last_id), Some(right_first_id)) = (
        left.ordered_edges.last().copied(),
        right.ordered_edges.first().copied(),
    ) else {
        return false;
    };
    let left_last = &tvfg.edges[left_last_id as usize];
    let right_first = &tvfg.edges[right_first_id as usize];
    if left_last.provenance.execution_index >= right_first.provenance.execution_index {
        return false;
    }
    if left_last.to != right_first.from || left_last.asset != right_first.asset {
        return false;
    }
    let bridge = left_last.to;
    let merged: BTreeSet<EdgeId> = left.edge_ids.union(&right.edge_ids).copied().collect();
    let ordered = ordered_edges_for(&merged, tvfg);
    if ordered.len() < 3 {
        return false;
    }
    let participants = participants_for_edges(&ordered, tvfg);
    let net_deltas = net_deltas_for_edges(&ordered, &participants, tvfg);
    let bridge_lane = left_last.asset;
    net_deltas
        .get(&bridge)
        .and_then(|lanes| lanes.get(&bridge_lane))
        .copied()
        .unwrap_or(I256::ZERO)
        .is_zero()
}

fn transaction_route_fragments_connect(
    left: &StructuralPrimitive,
    right: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    if left.kind == StructuralPrimitiveKind::ExchangeLeg
        && right.kind == StructuralPrimitiveKind::ExchangeLeg
    {
        return route_exchange_legs_connect(left, right, tvfg);
    }

    let (Some(left_last_id), Some(right_first_id)) = (
        left.ordered_edges.last().copied(),
        right.ordered_edges.first().copied(),
    ) else {
        return false;
    };
    let left_last = &tvfg.edges[left_last_id as usize];
    let right_first = &tvfg.edges[right_first_id as usize];
    if left_last.provenance.execution_index >= right_first.provenance.execution_index {
        return false;
    }
    if left_last.to != right_first.from {
        return false;
    }
    let bridge = left_last.to;
    let merged: BTreeSet<EdgeId> = left.edge_ids.union(&right.edge_ids).copied().collect();
    let ordered = ordered_edges_for(&merged, tvfg);
    let participants = participants_for_edges(&ordered, tvfg);
    let net_deltas = net_deltas_for_edges(&ordered, &participants, tvfg);
    let bridge_lane = left_last.asset;
    net_deltas
        .get(&bridge)
        .and_then(|lanes| lanes.get(&bridge_lane))
        .copied()
        .unwrap_or(I256::ZERO)
        .is_zero()
}

fn is_route_like_kind(kind: StructuralPrimitiveKind) -> bool {
    matches!(
        kind,
        StructuralPrimitiveKind::MultiHopRoute
            | StructuralPrimitiveKind::TransactionRoute
            | StructuralPrimitiveKind::ClosedCycle
            | StructuralPrimitiveKind::ProfitableClosedCycle
    )
}

fn build_transaction_route_primitive(
    id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> Option<StructuralPrimitive> {
    let ordered_edges = ordered_edges_for(&edge_ids, tvfg);
    if ordered_edges.len() < 3 || !ordered_by_execution(&ordered_edges, tvfg) {
        return None;
    }
    if ordered_edges.iter().any(|edge_id| {
        let edge = &tvfg.edges[*edge_id as usize];
        edge.mint || edge.burn || edge.provenance.origin_uncertain
    }) {
        return None;
    }
    let lanes = lanes_for_edges(&ordered_edges, tvfg);
    if lanes.len() < 2 {
        return None;
    }
    let participants = participants_for_edges(&ordered_edges, tvfg);
    let net_deltas = net_deltas_for_edges(&ordered_edges, &participants, tvfg);
    Some(StructuralPrimitive {
        id,
        kind: StructuralPrimitiveKind::TransactionRoute,
        scope_id,
        actor: scope.actor_candidates.first().copied(),
        participant_nodes: participants,
        lanes,
        edge_ids,
        ordered_edges,
        net_deltas,
        invariants: vec![
            StructuralInvariant::OrderedByExecutionIndex,
            StructuralInvariant::NoMintOrBurn,
            StructuralInvariant::IntermediateLaneNeutrality,
        ],
        evidence: scope.evidence.clone(),
        refusal_reasons: Vec::new(),
        residual_reasons: Vec::new(),
    })
}

/// Merge cross-scope structural fragments when their combined edges form an exchange route.
fn merge_cross_scope_ambiguous_closed_systems(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    let mut seen_fingerprints: BTreeSet<Vec<BTreeSet<EdgeId>>> = BTreeSet::new();
    let mut iterations = 0u32;
    loop {
        iterations = iterations.saturating_add(1);
        let before = cross_scope_merge_fingerprint(primitives);
        if !seen_fingerprints.insert(before.clone()) {
            // #region agent log
            {
                use crate::agent_debug;
                agent_debug::log(
                    "H3",
                    "primitives.rs:merge_cross_scope_ambiguous_closed_systems",
                    "cross-scope merge stopped: fingerprint cycle",
                    serde_json::json!({
                        "iterations": iterations,
                        "fragment_count": primitives.iter().filter(|p| is_cross_scope_merge_fragment(p)).count(),
                    }),
                );
            }
            // #endregion
            break;
        }
        // #region agent log
        if iterations == 1 || iterations % 100 == 0 {
            use crate::agent_debug;
            agent_debug::log(
                "H3",
                "primitives.rs:merge_cross_scope_ambiguous_closed_systems",
                "cross-scope merge loop iteration",
                serde_json::json!({
                    "iterations": iterations,
                    "fragment_count": primitives.iter().filter(|p| is_cross_scope_merge_fragment(p)).count(),
                }),
            );
        }
        // #endregion
        let fragment_indices: Vec<usize> = primitives
            .iter()
            .enumerate()
            .filter(|(_, primitive)| is_cross_scope_merge_fragment(primitive))
            .map(|(index, _)| index)
            .collect();
        if fragment_indices.len() < 2 {
            return;
        }

        let mut merged = None;
        let ambiguous_indices: Vec<usize> = fragment_indices
            .iter()
            .copied()
            .filter(|index| {
                primitives[*index].kind == StructuralPrimitiveKind::AmbiguousClosedSystem
            })
            .collect();

        'ambiguous_pairs: for left_pos in 0..ambiguous_indices.len() {
            for right_pos in (left_pos + 1)..ambiguous_indices.len() {
                let left = &primitives[ambiguous_indices[left_pos]];
                let right = &primitives[ambiguous_indices[right_pos]];
                if !cross_scope_merge_allowed(left, right, tvfg) {
                    continue;
                }
                if let Some(decomposed) =
                    try_decompose_merged_cross_scope_primitives(left, right, *next_id, tvfg, scopes)
                {
                    merged = Some((
                        ambiguous_indices[left_pos],
                        ambiguous_indices[right_pos],
                        decomposed,
                    ));
                    break 'ambiguous_pairs;
                }
            }
        }

        if merged.is_none() {
            let mut candidate_pairs: Vec<(usize, usize)> = Vec::new();
            for left_pos in 0..fragment_indices.len() {
                for right_pos in (left_pos + 1)..fragment_indices.len() {
                    let left = &primitives[fragment_indices[left_pos]];
                    let right = &primitives[fragment_indices[right_pos]];
                    if cross_scope_merge_allowed(left, right, tvfg) {
                        candidate_pairs.push((left_pos, right_pos));
                    }
                }
            }
            candidate_pairs.sort_by_key(|(left_pos, right_pos)| {
                let left = &primitives[fragment_indices[*left_pos]];
                let right = &primitives[fragment_indices[*right_pos]];
                let ambiguous_pair = left.kind == StructuralPrimitiveKind::AmbiguousClosedSystem
                    && right.kind == StructuralPrimitiveKind::AmbiguousClosedSystem;
                (
                    std::cmp::Reverse(ambiguous_pair),
                    std::cmp::Reverse(left.edge_ids.len() + right.edge_ids.len()),
                )
            });
            for (left_pos, right_pos) in candidate_pairs {
                let left = &primitives[fragment_indices[left_pos]];
                let right = &primitives[fragment_indices[right_pos]];
                if let Some(decomposed) =
                    try_decompose_merged_cross_scope_primitives(left, right, *next_id, tvfg, scopes)
                {
                    merged = Some((
                        fragment_indices[left_pos],
                        fragment_indices[right_pos],
                        decomposed,
                    ));
                    break;
                }
            }
        }

        let Some((left_index, right_index, decomposed)) = merged else {
            return;
        };

        let remove_hi = left_index.max(right_index);
        let remove_lo = left_index.min(right_index);
        primitives.remove(remove_hi);
        primitives.remove(remove_lo);
        *next_id = decomposed
            .iter()
            .map(|primitive| primitive.id)
            .max()
            .map_or(*next_id, |id| id.saturating_add(1))
            .max(*next_id);
        primitives.extend(decomposed);

        if cross_scope_merge_fingerprint(primitives) == before {
            break;
        }
    }
}

fn cross_scope_merge_fingerprint(primitives: &[StructuralPrimitive]) -> Vec<BTreeSet<EdgeId>> {
    let mut sets: Vec<_> = primitives
        .iter()
        .filter(|primitive| is_cross_scope_merge_fragment(primitive))
        .map(|primitive| primitive.edge_ids.clone())
        .collect();
    sets.sort_by(|left, right| left.iter().next().cmp(&right.iter().next()));
    sets
}

fn is_cross_scope_merge_fragment(primitive: &StructuralPrimitive) -> bool {
    match primitive.kind {
        StructuralPrimitiveKind::AmbiguousClosedSystem => primitive.lanes.len() == 1,
        StructuralPrimitiveKind::LinearFlow => {
            primitive.lanes.len() == 1 && primitive.edge_ids.len() == 1
        }
        StructuralPrimitiveKind::MultiHopRoute
        | StructuralPrimitiveKind::TransactionRoute
        | StructuralPrimitiveKind::ExchangeLeg
        | StructuralPrimitiveKind::ClosedCycle
        | StructuralPrimitiveKind::ProfitableClosedCycle => true,
        _ => false,
    }
}

fn is_single_edge_linear(primitive: &StructuralPrimitive) -> bool {
    primitive.kind == StructuralPrimitiveKind::LinearFlow && primitive.edge_ids.len() == 1
}

fn cross_scope_merge_allowed(
    left: &StructuralPrimitive,
    right: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    if left.scope_id == right.scope_id {
        return left.kind == StructuralPrimitiveKind::ExchangeLeg
            && right.kind == StructuralPrimitiveKind::ExchangeLeg
            && exchange_leg_chain_merge_allowed(left, right, tvfg);
    }
    if left.kind == StructuralPrimitiveKind::ExchangeLeg
        && right.kind == StructuralPrimitiveKind::ExchangeLeg
    {
        return exchange_leg_chain_merge_allowed(left, right, tvfg);
    }
    if (left.kind == StructuralPrimitiveKind::ExchangeLeg && is_single_edge_linear(right))
        || (right.kind == StructuralPrimitiveKind::ExchangeLeg && is_single_edge_linear(left))
    {
        return false;
    }
    if is_native_settlement_envelope(left, tvfg) || is_native_settlement_envelope(right, tvfg) {
        return false;
    }
    if is_external_actor_boundary_leg(left, right, tvfg)
        || is_external_actor_boundary_leg(right, left, tvfg)
    {
        return false;
    }
    if left.kind == StructuralPrimitiveKind::AmbiguousClosedSystem
        && right.kind == StructuralPrimitiveKind::AmbiguousClosedSystem
        && left.lanes.len() == 1
        && right.lanes.len() == 1
    {
        return true;
    }
    if !is_swap_route_fragment(left, tvfg) || !is_swap_route_fragment(right, tvfg) {
        return false;
    }
    shared_merge_anchor(left, right, tvfg)
        || (is_single_edge_linear(left) && linear_extends_envelope(left, right, tvfg))
        || (is_single_edge_linear(right) && linear_extends_envelope(right, left, tvfg))
}

fn is_actor_node(node: NodeId, primitive: &StructuralPrimitive, tvfg: &TVFG) -> bool {
    primitive
        .actor
        .and_then(|actor| tvfg.by_address.get(&actor).copied())
        == Some(node)
}

fn shared_merge_anchor(
    left: &StructuralPrimitive,
    right: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    left.participant_nodes
        .intersection(&right.participant_nodes)
        .any(|node| !is_actor_node(*node, left, tvfg) && !is_actor_node(*node, right, tvfg))
}

fn swap_edge_count_in_primitive(primitive: &StructuralPrimitive, tvfg: &TVFG) -> usize {
    primitive
        .edge_ids
        .iter()
        .filter(|edge_id| {
            let edge = &tvfg.edges[**edge_id as usize];
            !edge.mint
                && !edge.burn
                && !edge.provenance.origin_uncertain
                && edge.asset_kind != AssetKind::Native
        })
        .count()
}

fn is_swap_route_fragment(primitive: &StructuralPrimitive, tvfg: &TVFG) -> bool {
    match primitive.kind {
        StructuralPrimitiveKind::AmbiguousClosedSystem => {
            (!is_native_settlement_envelope(primitive, tvfg) && primitive.lanes.len() == 1)
                || swap_edge_count_in_primitive(primitive, tvfg) >= 3
        }
        StructuralPrimitiveKind::LinearFlow => {
            is_single_edge_linear(primitive)
                && primitive.ordered_edges.first().is_some_and(|edge_id| {
                    tvfg.edges[*edge_id as usize].asset_kind != AssetKind::Native
                })
        }
        StructuralPrimitiveKind::MultiHopRoute
        | StructuralPrimitiveKind::TransactionRoute
        | StructuralPrimitiveKind::ExchangeLeg
        | StructuralPrimitiveKind::ClosedCycle
        | StructuralPrimitiveKind::ProfitableClosedCycle => true,
        _ => false,
    }
}

fn exchange_leg_chain_merge_allowed(
    left: &StructuralPrimitive,
    right: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    let (Some(left_last_id), Some(right_first_id)) = (
        left.ordered_edges.last().copied(),
        right.ordered_edges.first().copied(),
    ) else {
        return false;
    };
    let left_last = &tvfg.edges[left_last_id as usize];
    let right_first = &tvfg.edges[right_first_id as usize];
    if left_last.provenance.execution_index >= right_first.provenance.execution_index {
        return false;
    }
    let bridge = if left_last.to == right_first.from {
        left_last.to
    } else {
        return false;
    };
    let merged: BTreeSet<EdgeId> = left.edge_ids.union(&right.edge_ids).copied().collect();
    let ordered = ordered_edges_for(&merged, tvfg);
    if ordered.len() < 3 {
        return false;
    }
    let participants = participants_for_edges(&ordered, tvfg);
    let net_deltas = net_deltas_for_edges(&ordered, &participants, tvfg);
    let bridge_lane = left_last.asset;
    let bridge_delta = net_deltas
        .get(&bridge)
        .and_then(|lanes| lanes.get(&bridge_lane))
        .copied()
        .unwrap_or(I256::ZERO);
    if !bridge_delta.is_zero() {
        return false;
    }
    let Some(&last_edge_id) = ordered.last() else {
        return false;
    };
    let first_lane = tvfg.edges[ordered[0] as usize].asset;
    let last_lane = tvfg.edges[last_edge_id as usize].asset;
    if first_lane == last_lane {
        return true;
    }
    [first_lane, last_lane].iter().all(|lane| {
        net_deltas
            .get(&bridge)
            .and_then(|lanes| lanes.get(lane))
            .copied()
            .unwrap_or(I256::ZERO)
            .is_zero()
    })
}

fn is_native_settlement_envelope(primitive: &StructuralPrimitive, tvfg: &TVFG) -> bool {
    primitive.kind == StructuralPrimitiveKind::AmbiguousClosedSystem
        && !primitive.ordered_edges.is_empty()
        && primitive
            .ordered_edges
            .iter()
            .all(|edge_id| tvfg.edges[*edge_id as usize].asset_kind == AssetKind::Native)
}

fn upgrade_multi_lane_route_to_profitable_cycle(
    route: &StructuralPrimitive,
    ordered_edges: &[EdgeId],
    tvfg: &TVFG,
    passive_nodes: &BTreeSet<NodeId>,
) -> Option<StructuralPrimitive> {
    if ordered_edges.len() < 2 {
        return None;
    }
    let first_lane = tvfg.edges[*ordered_edges.first()? as usize].asset;
    let last_lane = tvfg.edges[*ordered_edges.last()? as usize].asset;
    let profit_lane = route.lanes.iter().copied().find(|&lane| {
        is_profitable_closed_cycle(
            ordered_edges,
            &route.participant_nodes,
            &route.net_deltas,
            lane,
            tvfg,
        )
    })?;
    // Conduit swap: profit on the entry lane of an open cross-asset route stays a route.
    //
    // Exception (flash-swap arbitrage): when the cross-asset output (`last_lane`)
    // is never delivered to an economic end-user but is a pure pool-to-pool
    // passthrough (the flash-swap repayment), the route is not an open conduit
    // swap — it is a cycle that closes in `profit_lane` for the sole beneficiary.
    // Upgrade it. Without a registry the passive set is empty, so this exception
    // never fires and the original conduit behaviour is preserved.
    if first_lane != last_lane
        && profit_lane == first_lane
        && output_delivered_to_economic_party(route, last_lane, passive_nodes)
    {
        return None;
    }
    let lane_count = route.lanes.len();
    if first_lane == last_lane {
        if lane_count < 2 {
            return None;
        }
    } else if lane_count < 2 || ordered_edges.len() < 3 {
        return None;
    }
    let mut invariants = route.invariants.clone();
    invariants.push(StructuralInvariant::UniqueProfitBeneficiary);
    invariants.push(StructuralInvariant::SameLaneProfit);
    Some(StructuralPrimitive {
        kind: StructuralPrimitiveKind::ProfitableClosedCycle,
        invariants,
        ..route.clone()
    })
}

fn is_external_actor_boundary_leg(
    linear: &StructuralPrimitive,
    envelope: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    if !is_single_edge_linear(linear) {
        return false;
    }
    let Some(edge_id) = linear.ordered_edges.first() else {
        return false;
    };
    let Some(edge) = tvfg.edges.get(*edge_id as usize) else {
        return false;
    };
    let from_in = envelope.participant_nodes.contains(&edge.from);
    let to_in = envelope.participant_nodes.contains(&edge.to);
    if from_in && to_in {
        return false;
    }
    let Some(actor) = envelope.actor else {
        return false;
    };
    let Some(&actor_node) = tvfg.by_address.get(&actor) else {
        return false;
    };
    !from_in && to_in && actor_node == edge.to
}

fn linear_extends_envelope(
    linear: &StructuralPrimitive,
    envelope: &StructuralPrimitive,
    tvfg: &TVFG,
) -> bool {
    let Some(edge_id) = linear.ordered_edges.first() else {
        return false;
    };
    let Some(edge) = tvfg.edges.get(*edge_id as usize) else {
        return false;
    };
    let from_in = envelope.participant_nodes.contains(&edge.from);
    let to_in = envelope.participant_nodes.contains(&edge.to);
    if from_in && to_in {
        return true;
    }
    if from_in != to_in {
        if let Some(actor) = envelope.actor {
            if let Some(&actor_node) = tvfg.by_address.get(&actor) {
                if actor_node == edge.to && !from_in {
                    return false;
                }
            }
        }
        return true;
    }
    false
}

fn try_decompose_merged_cross_scope_primitives(
    left: &StructuralPrimitive,
    right: &StructuralPrimitive,
    first_id: u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) -> Option<Vec<StructuralPrimitive>> {
    let merged_edges: BTreeSet<EdgeId> = left.edge_ids.union(&right.edge_ids).copied().collect();
    let merged_edge_list: Vec<EdgeId> = merged_edges.iter().copied().collect();
    let ordered_merged = ordered_edges_for(&merged_edges, tvfg);
    let merged_lanes = lanes_for_edges(&ordered_merged, tvfg);
    if merged_lanes.len() < 2 {
        return None;
    }
    let first_lane = tvfg.edges[*ordered_merged.first()? as usize].asset;
    let last_lane = tvfg.edges[*ordered_merged.last()? as usize].asset;

    let scope_id = scope_id_for_edges(&merged_edge_list, scopes, left.scope_id);
    let scope = scopes.scopes.get(&scope_id)?;

    let classified = classify_edge_set(first_id, scope_id, scope, merged_edges.clone(), tvfg);
    let merge_has_native = merged_edges
        .iter()
        .any(|edge_id| tvfg.edges[*edge_id as usize].asset_kind == AssetKind::Native);

    if first_lane == last_lane {
        return match classified.kind {
            StructuralPrimitiveKind::ProfitableClosedCycle
            | StructuralPrimitiveKind::ClosedCycle => {
                if merge_has_native {
                    None
                } else {
                    Some(vec![classified])
                }
            }
            _ => None,
        };
    }

    match classified.kind {
        StructuralPrimitiveKind::ProfitableClosedCycle if !merge_has_native => {
            return Some(vec![classified]);
        }
        StructuralPrimitiveKind::ExchangeLeg => {
            return Some(vec![classified]);
        }
        StructuralPrimitiveKind::MultiHopRoute => {
            if let Some(profitable) = upgrade_multi_lane_route_to_profitable_cycle(
                &classified,
                &ordered_merged,
                tvfg,
                &BTreeSet::new(),
            ) {
                return Some(vec![profitable]);
            }
        }
        _ => {}
    }

    let next_id = first_id.saturating_add(1);
    if let Some(decomposed) = decompose_cross_asset_closed_system(
        next_id,
        scope_id,
        scope,
        &merged_edges,
        tvfg,
        scopes,
        true,
    ) {
        if decomposed
            .iter()
            .any(|primitive| primitive.kind == StructuralPrimitiveKind::ExchangeLeg)
        {
            return Some(decomposed);
        }
    }

    if let Some(decomposed) = decompose_consecutive_exchange_legs(
        next_id,
        scope_id,
        scope,
        &merged_edges,
        tvfg,
        scopes,
        true,
    ) {
        if decomposed
            .iter()
            .any(|primitive| primitive.kind == StructuralPrimitiveKind::ExchangeLeg)
        {
            return Some(decomposed);
        }
    }

    if let Some(route) = try_build_cross_scope_route(
        first_id,
        scope_id,
        scope,
        &ordered_merged,
        merged_edges,
        tvfg,
    ) {
        if let Some(profitable) = upgrade_multi_lane_route_to_profitable_cycle(
            &route,
            &ordered_merged,
            tvfg,
            &BTreeSet::new(),
        ) {
            return Some(vec![profitable]);
        }
        return Some(vec![route]);
    }

    None
}

fn try_build_cross_scope_route(
    id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    ordered_edges: &[EdgeId],
    edge_ids: BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> Option<StructuralPrimitive> {
    let lanes = lanes_for_edges(ordered_edges, tvfg);
    if lanes.len() < 2 || ordered_edges.len() < 2 {
        return None;
    }
    if !ordered_by_execution(ordered_edges, tvfg) {
        return None;
    }
    if ordered_edges.iter().any(|edge_id| {
        let edge = &tvfg.edges[*edge_id as usize];
        edge.mint || edge.burn || edge.provenance.origin_uncertain
    }) {
        return None;
    }
    let participants = participants_for_edges(ordered_edges, tvfg);
    let net_deltas = net_deltas_for_edges(ordered_edges, &participants, tvfg);
    Some(StructuralPrimitive {
        id,
        kind: StructuralPrimitiveKind::MultiHopRoute,
        scope_id,
        actor: scope.actor_candidates.first().copied(),
        participant_nodes: participants,
        lanes,
        edge_ids,
        ordered_edges: ordered_edges.to_vec(),
        net_deltas,
        invariants: vec![
            StructuralInvariant::EdgeClosed,
            StructuralInvariant::OrderedByExecutionIndex,
            StructuralInvariant::NoMintOrBurn,
            StructuralInvariant::IntermediateLaneNeutrality,
        ],
        evidence: scope.evidence.clone(),
        refusal_reasons: Vec::new(),
        residual_reasons: Vec::new(),
    })
}

pub(crate) fn scope_id_for_edges(edge_ids: &[EdgeId], scopes: &ScopeTree, fallback: u32) -> u32 {
    let mut counts = BTreeMap::<u32, usize>::new();
    for edge_id in edge_ids {
        if let Some(leaf_scope) = scopes.edge_to_leaf.get(edge_id) {
            *counts.entry(*leaf_scope).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(scope_id, _)| scope_id)
        .unwrap_or(fallback)
}

fn decompose_cross_asset_closed_system(
    first_id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: &BTreeSet<EdgeId>,
    tvfg: &TVFG,
    scopes: &ScopeTree,
    include_residual: bool,
) -> Option<Vec<StructuralPrimitive>> {
    let ordered_edges = ordered_edges_for(edge_ids, tvfg);
    let participants = participants_for_edges(&ordered_edges, tvfg);
    let lanes = lanes_for_edges(&ordered_edges, tvfg);
    if ordered_edges.len() <= 2
        || lanes.len() < 2
        || !ordered_by_execution(&ordered_edges, tvfg)
        || ordered_edges.iter().any(|edge_id| {
            let edge = &tvfg.edges[*edge_id as usize];
            edge.mint || edge.burn || edge.provenance.origin_uncertain
        })
        || !edge_closed(edge_ids, &ordered_edges, &participants, &lanes, tvfg)
    {
        return None;
    }

    let net_deltas = net_deltas_for_edges(&ordered_edges, &participants, tvfg);
    let conduits: BTreeSet<NodeId> = participants
        .iter()
        .copied()
        .filter(|node_id| node_is_neutral(*node_id, &net_deltas))
        .collect();
    if conduits.is_empty() {
        return None;
    }

    let economic_nodes: Vec<NodeId> = participants
        .iter()
        .copied()
        .filter(|node_id| !conduits.contains(node_id))
        .filter(|node_id| node_has_non_zero_delta(*node_id, &net_deltas))
        .collect();
    if economic_nodes.len() < 2 {
        return None;
    }

    let mut candidates = Vec::new();
    for left_index in 0..economic_nodes.len() {
        for right in &economic_nodes[(left_index + 1)..] {
            let left = economic_nodes[left_index];
            let Some(pair_lanes) = opposite_two_lane_deltas(left, *right, &net_deltas) else {
                continue;
            };
            if other_non_conduit_participates_in_lanes(
                left,
                *right,
                &economic_nodes,
                &pair_lanes,
                &net_deltas,
            ) {
                continue;
            }
            let candidate_edges =
                conduit_pair_edges(left, *right, &conduits, &pair_lanes, &ordered_edges, tvfg);
            if candidate_edges.len() < 2 {
                continue;
            }
            let first_execution = candidate_edges
                .iter()
                .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
                .min()
                .unwrap_or_default();
            candidates.push((first_execution, left, *right, pair_lanes, candidate_edges));
        }
    }
    candidates
        .sort_by_key(|(first_execution, left, right, _, _)| (*first_execution, *left, *right));

    let mut next_id = first_id;
    let mut consumed_edges = BTreeSet::new();
    let mut primitives = Vec::new();
    for (_, left, right, pair_lanes, candidate_edges) in candidates {
        if candidate_edges
            .iter()
            .any(|edge_id| consumed_edges.contains(edge_id))
        {
            continue;
        }
        let candidate_set: BTreeSet<EdgeId> = candidate_edges.iter().copied().collect();
        let participant_nodes = participants_for_edges(&candidate_edges, tvfg);
        let lanes = pair_lanes.iter().copied().collect();
        let net_deltas = net_deltas_for_edges(&candidate_edges, &participant_nodes, tvfg);
        let leg_scope_id = scope_id_for_edges(&candidate_edges, scopes, scope_id);
        primitives.push(StructuralPrimitive {
            id: next_id,
            kind: StructuralPrimitiveKind::ExchangeLeg,
            scope_id: leg_scope_id,
            actor: actor_for_decomposed_pair(left, right, &candidate_edges, scope, tvfg),
            participant_nodes,
            lanes,
            edge_ids: candidate_set,
            ordered_edges: candidate_edges.clone(),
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
        });
        next_id = next_id.saturating_add(1);
        consumed_edges.extend(candidate_edges);
    }

    if primitives.is_empty() {
        return None;
    }

    let remaining_edges: BTreeSet<EdgeId> = edge_ids.difference(&consumed_edges).copied().collect();
    if include_residual && !remaining_edges.is_empty() {
        let ordered_remaining = ordered_edges_for(&remaining_edges, tvfg);
        let participants = participants_for_edges(&ordered_remaining, tvfg);
        let lanes = lanes_for_edges(&ordered_remaining, tvfg);
        let net_deltas = net_deltas_for_edges(&ordered_remaining, &participants, tvfg);
        primitives.push(StructuralPrimitive {
            id: next_id,
            kind: StructuralPrimitiveKind::AmbiguousClosedSystem,
            scope_id,
            actor: scope.actor_candidates.first().copied(),
            participant_nodes: participants,
            lanes,
            edge_ids: remaining_edges,
            ordered_edges: ordered_remaining,
            net_deltas,
            invariants: vec![
                StructuralInvariant::OrderedByExecutionIndex,
                StructuralInvariant::NoMintOrBurn,
                StructuralInvariant::OriginCertain,
            ],
            evidence: scope.evidence.clone(),
            refusal_reasons: Vec::new(),
            residual_reasons: Vec::new(),
        });
    }

    Some(primitives)
}

/// Split a closed multi-edge scope into `ExchangeLeg` primitives by scanning consecutive
/// execution-ordered edge pairs (conduit-mediated swaps: `A→B` then `B→A` on different assets).
fn decompose_consecutive_exchange_legs(
    first_id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: &BTreeSet<EdgeId>,
    tvfg: &TVFG,
    scopes: &ScopeTree,
    include_residual: bool,
) -> Option<Vec<StructuralPrimitive>> {
    let ordered_edges = ordered_edges_for(edge_ids, tvfg);
    if ordered_edges.len() < 2 {
        return None;
    }

    let mut next_id = first_id;
    let mut consumed_edges = BTreeSet::new();
    let mut primitives = Vec::new();
    let mut index = 0usize;
    while index + 1 < ordered_edges.len() {
        let pair = [ordered_edges[index], ordered_edges[index + 1]];
        if !exchange_leg_closed(&pair, tvfg) {
            index += 1;
            continue;
        }
        let participant_nodes = participants_for_edges(&pair, tvfg);
        let lanes = lanes_for_edges(&pair, tvfg);
        let net_deltas = net_deltas_for_edges(&pair, &participant_nodes, tvfg);
        let edge0 = &tvfg.edges[pair[0] as usize];
        let actor = if edge0.from != tvfg.mint_source && edge0.from != tvfg.burn_sink {
            Some(tvfg.nodes[&edge0.from].address)
        } else {
            scope.actor_candidates.first().copied()
        };
        let leg_scope_id = scope_id_for_edges(&pair, scopes, scope_id);
        primitives.push(StructuralPrimitive {
            id: next_id,
            kind: StructuralPrimitiveKind::ExchangeLeg,
            scope_id: leg_scope_id,
            actor,
            participant_nodes,
            lanes,
            edge_ids: BTreeSet::from(pair),
            ordered_edges: pair.to_vec(),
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
        });
        next_id = next_id.saturating_add(1);
        consumed_edges.extend(pair);
        index += 2;
    }

    if primitives.is_empty() {
        return None;
    }

    let remaining_edges: BTreeSet<EdgeId> = edge_ids.difference(&consumed_edges).copied().collect();
    if include_residual && !remaining_edges.is_empty() {
        let ordered_remaining = ordered_edges_for(&remaining_edges, tvfg);
        let participants = participants_for_edges(&ordered_remaining, tvfg);
        let lanes = lanes_for_edges(&ordered_remaining, tvfg);
        let net_deltas = net_deltas_for_edges(&ordered_remaining, &participants, tvfg);
        primitives.push(StructuralPrimitive {
            id: next_id,
            kind: StructuralPrimitiveKind::AmbiguousClosedSystem,
            scope_id,
            actor: scope.actor_candidates.first().copied(),
            participant_nodes: participants,
            lanes,
            edge_ids: remaining_edges,
            ordered_edges: ordered_remaining,
            net_deltas,
            invariants: vec![
                StructuralInvariant::OrderedByExecutionIndex,
                StructuralInvariant::NoMintOrBurn,
                StructuralInvariant::OriginCertain,
            ],
            evidence: scope.evidence.clone(),
            refusal_reasons: Vec::new(),
            residual_reasons: Vec::new(),
        });
    }

    Some(primitives)
}

fn classify_edge_set(
    id: u32,
    scope_id: u32,
    scope: &crate::l3_structure::scope_tree::FlowScope,
    edge_ids: BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> StructuralPrimitive {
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

    if !has_mint_or_burn && edge_closed(&edge_ids, &ordered_edges, &participants, &lanes, tvfg) {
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
        let base_kind = if lanes_equivalent(first_lane, last_lane) {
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

fn node_is_neutral(node_id: NodeId, net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>) -> bool {
    net_deltas
        .get(&node_id)
        .is_some_and(|deltas| deltas.values().all(|delta| delta.is_zero()))
}

fn node_has_non_zero_delta(
    node_id: NodeId,
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
) -> bool {
    net_deltas
        .get(&node_id)
        .is_some_and(|deltas| deltas.values().any(|delta| !delta.is_zero()))
}

fn opposite_two_lane_deltas(
    left: NodeId,
    right: NodeId,
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
) -> Option<[LaneId; 2]> {
    let left_deltas = non_zero_lane_deltas(left, net_deltas);
    let right_deltas = non_zero_lane_deltas(right, net_deltas);
    if left_deltas.len() != 2 || right_deltas.len() != 2 {
        return None;
    }
    let left_lanes: BTreeSet<LaneId> = left_deltas.iter().map(|(lane, _)| *lane).collect();
    let right_lanes: BTreeSet<LaneId> = right_deltas.iter().map(|(lane, _)| *lane).collect();
    if left_lanes != right_lanes {
        return None;
    }
    for (lane, left_delta) in &left_deltas {
        let right_delta = right_deltas
            .iter()
            .find_map(|(right_lane, delta)| (*right_lane == *lane).then_some(*delta))?;
        if *left_delta != -right_delta {
            return None;
        }
    }
    let mut lanes: Vec<LaneId> = left_lanes.into_iter().collect();
    lanes.sort_unstable();
    Some([lanes[0], lanes[1]])
}

fn non_zero_lane_deltas(
    node_id: NodeId,
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
) -> Vec<(LaneId, I256)> {
    net_deltas
        .get(&node_id)
        .into_iter()
        .flat_map(|deltas| deltas.iter())
        .filter_map(|(lane, delta)| (!delta.is_zero()).then_some((*lane, *delta)))
        .collect()
}

fn other_non_conduit_participates_in_lanes(
    left: NodeId,
    right: NodeId,
    economic_nodes: &[NodeId],
    lanes: &[LaneId; 2],
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, I256>>,
) -> bool {
    economic_nodes
        .iter()
        .copied()
        .filter(|node_id| *node_id != left && *node_id != right)
        .any(|node_id| {
            net_deltas.get(&node_id).is_some_and(|deltas| {
                lanes
                    .iter()
                    .any(|lane| !deltas.get(lane).copied().unwrap_or(I256::ZERO).is_zero())
            })
        })
}

fn conduit_pair_edges(
    left: NodeId,
    right: NodeId,
    conduits: &BTreeSet<NodeId>,
    lanes: &[LaneId; 2],
    ordered_edges: &[EdgeId],
    tvfg: &TVFG,
) -> Vec<EdgeId> {
    let allowed_nodes: BTreeSet<NodeId> = conduits.iter().copied().chain([left, right]).collect();
    let pair_lanes = BTreeSet::from(*lanes);
    ordered_edges
        .iter()
        .copied()
        .filter(|edge_id| {
            let edge = &tvfg.edges[*edge_id as usize];
            pair_lanes.contains(&edge.asset)
                && allowed_nodes.contains(&edge.from)
                && allowed_nodes.contains(&edge.to)
        })
        .collect()
}

fn actor_for_decomposed_pair(
    left: NodeId,
    right: NodeId,
    ordered_edges: &[EdgeId],
    scope: &crate::l3_structure::scope_tree::FlowScope,
    tvfg: &TVFG,
) -> Option<alloy_primitives::Address> {
    ordered_edges
        .iter()
        .find_map(|edge_id| {
            let edge = &tvfg.edges[*edge_id as usize];
            (edge.from == left || edge.from == right)
                .then(|| tvfg.nodes.get(&edge.from).map(|node| node.address))
                .flatten()
        })
        .or_else(|| {
            [left, right]
                .into_iter()
                .filter_map(|node_id| tvfg.nodes.get(&node_id).map(|node| node.address))
                .find(|address| scope.actor_candidates.contains(address))
        })
        .or_else(|| scope.actor_candidates.first().copied())
}

pub(crate) fn ordered_edges_for(edge_ids: &BTreeSet<EdgeId>, tvfg: &TVFG) -> Vec<EdgeId> {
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

pub(crate) fn participants_for_edges(edge_ids: &[EdgeId], tvfg: &TVFG) -> BTreeSet<NodeId> {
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

pub(crate) fn lanes_for_edges(edge_ids: &[EdgeId], tvfg: &TVFG) -> BTreeSet<LaneId> {
    edge_ids
        .iter()
        .map(|edge_id| tvfg.edges[*edge_id as usize].asset)
        .collect()
}

pub(crate) fn net_deltas_for_edges(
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

pub(crate) fn ordered_by_execution(edge_ids: &[EdgeId], tvfg: &TVFG) -> bool {
    edge_ids.windows(2).all(|window| {
        let lhs = &tvfg.edges[window[0] as usize];
        let rhs = &tvfg.edges[window[1] as usize];
        lhs.provenance.execution_index < rhs.provenance.execution_index
    })
}

fn edge_closed(
    enclosing_edge_ids: &BTreeSet<EdgeId>,
    classified_edge_ids: &[EdgeId],
    participants: &BTreeSet<NodeId>,
    lanes: &BTreeSet<LaneId>,
    tvfg: &TVFG,
) -> bool {
    let classified: BTreeSet<EdgeId> = classified_edge_ids.iter().copied().collect();
    for edge_id in enclosing_edge_ids {
        let edge = &tvfg.edges[*edge_id as usize];
        let touches_lane = lanes.contains(&edge.asset);
        let touches_participant =
            participants.contains(&edge.from) || participants.contains(&edge.to);
        if touches_lane && touches_participant && !classified.contains(edge_id) {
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
    if participants.len() < 2 {
        return false;
    }

    let mut winners = 0usize;
    let mut profit = I256::ZERO;
    for lane_map in net_deltas.values() {
        // Sum deltas across all lanes equivalent to base_lane (e.g. NativeEth + WETH)
        let base_delta = lane_map
            .iter()
            .filter(|(lane, _)| lanes_equivalent(**lane, base_lane))
            .map(|(_, delta)| *delta)
            .fold(I256::ZERO, |acc, d| acc.wrapping_add(d));
        if base_delta.is_positive() {
            let other_non_zero = lane_map
                .iter()
                .any(|(lane, delta)| !lanes_equivalent(*lane, base_lane) && !delta.is_zero());
            if !other_non_zero {
                winners += 1;
                profit = base_delta;
            }
        }
    }
    winners == 1 && profit_exceeds_dust_threshold(profit, ordered_edges, tvfg)
}

/// Returns true if the cross-asset output lane is delivered to an economic
/// end-user — i.e. some participant that is **not** a passive pool/infrastructure
/// node holds a positive net delta in `output_lane`. When true, the route is a
/// genuine open conduit swap (the output is someone's bought asset) and must stay
/// a route. When false, the `output_lane` only flows between passive pools (a
/// flash-swap repayment passthrough), so the route is a closed arbitrage cycle.
fn output_delivered_to_economic_party(
    route: &StructuralPrimitive,
    output_lane: LaneId,
    passive_nodes: &BTreeSet<NodeId>,
) -> bool {
    route.net_deltas.iter().any(|(node_id, lanes)| {
        !passive_nodes.contains(node_id)
            && lanes
                .get(&output_lane)
                .copied()
                .unwrap_or(I256::ZERO)
                .is_positive()
    })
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

pub(crate) fn intermediate_lane_neutrality(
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
