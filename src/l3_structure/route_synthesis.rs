//! Actor-centric and swap-blob transaction route synthesis.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;

use crate::l2_ledger::tvfg::{AssetKind, EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::primitives::{
    intermediate_lane_neutrality, lanes_for_edges, net_deltas_for_edges, ordered_by_execution,
    ordered_edges_for, participants_for_edges, scope_id_for_edges, StructuralInvariant,
    StructuralPrimitive, StructuralPrimitiveKind,
};
use crate::l3_structure::scope_tree::ScopeTree;

/// Extend route synthesis after fragment-based builders.
pub fn synthesize_actor_swap_routes(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    synthesize_routes_from_ambiguous_swap_blobs(primitives, next_id, tvfg, scopes);
    synthesize_cross_scope_actor_routes(primitives, next_id, tvfg, scopes);
    merge_orphan_exchange_legs_into_routes(primitives, next_id, tvfg, scopes);
    dedupe_overlapping_transaction_routes(primitives);
}

fn dedupe_overlapping_transaction_routes(primitives: &mut Vec<StructuralPrimitive>) {
    let mut remove = BTreeSet::<u32>::new();
    let route_ids: Vec<u32> = primitives
        .iter()
        .filter(|primitive| primitive.kind == StructuralPrimitiveKind::TransactionRoute)
        .map(|primitive| primitive.id)
        .collect();

    for left_id in &route_ids {
        if remove.contains(left_id) {
            continue;
        }
        let Some(left) = primitives.iter().find(|primitive| primitive.id == *left_id) else {
            continue;
        };
        for right_id in &route_ids {
            if left_id == right_id || remove.contains(right_id) {
                continue;
            }
            let Some(right) = primitives
                .iter()
                .find(|primitive| primitive.id == *right_id)
            else {
                continue;
            };
            if left.scope_id != right.scope_id || left.actor != right.actor {
                continue;
            }
            if left.edge_ids == right.edge_ids {
                remove.insert(*right_id);
                continue;
            }
            if left.edge_ids.is_subset(&right.edge_ids) {
                remove.insert(*left_id);
                break;
            }
            if right.edge_ids.is_subset(&left.edge_ids) {
                remove.insert(*right_id);
                continue;
            }
            if !left.edge_ids.is_disjoint(&right.edge_ids) {
                if left.edge_ids.len() >= right.edge_ids.len() {
                    remove.insert(*right_id);
                } else {
                    remove.insert(*left_id);
                    break;
                }
            }
        }
    }

    primitives.retain(|primitive| {
        primitive.kind != StructuralPrimitiveKind::TransactionRoute
            || !remove.contains(&primitive.id)
    });
}

fn synthesize_routes_from_ambiguous_swap_blobs(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    let candidates: Vec<(Address, BTreeSet<EdgeId>, u32)> = primitives
        .iter()
        .filter(|primitive| primitive.kind == StructuralPrimitiveKind::AmbiguousClosedSystem)
        .filter_map(|primitive| {
            let actor = primitive.actor?;
            let swap_edges = swap_edges_in_set(&primitive.edge_ids, tvfg);
            (swap_edges.len() >= 3).then_some((actor, swap_edges, primitive.scope_id))
        })
        .collect();

    for (actor, swap_edges, fallback_scope) in candidates {
        if route_edge_set_exists(primitives, &swap_edges) {
            continue;
        }
        if let Some(route) = build_transaction_route_for_actor(
            *next_id,
            actor,
            swap_edges,
            tvfg,
            scopes,
            fallback_scope,
        ) {
            *next_id = next_id.saturating_add(1);
            absorb_route_sources(primitives, &route);
            primitives.push(route);
        }
    }
}

fn absorb_route_sources(primitives: &mut Vec<StructuralPrimitive>, route: &StructuralPrimitive) {
    primitives.retain(|primitive| {
        if is_route_like_kind(primitive.kind) {
            return true;
        }
        if !is_absorbable_source_primitive(primitive.kind) {
            return true;
        }
        !primitive
            .edge_ids
            .iter()
            .all(|edge_id| route.edge_ids.contains(edge_id))
    });
}

fn is_absorbable_source_primitive(kind: StructuralPrimitiveKind) -> bool {
    matches!(
        kind,
        StructuralPrimitiveKind::ExchangeLeg
            | StructuralPrimitiveKind::AmbiguousClosedSystem
            | StructuralPrimitiveKind::LinearFlow
            | StructuralPrimitiveKind::MultiHopRoute
    )
}

fn synthesize_cross_scope_actor_routes(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    let mut by_actor: BTreeMap<Address, (BTreeSet<EdgeId>, u32)> = BTreeMap::new();
    for primitive in primitives.iter() {
        let Some(actor) = primitive.actor else {
            continue;
        };
        if !is_swap_source_primitive(primitive.kind) {
            continue;
        }
        let swap_edges = swap_edges_in_set(&primitive.edge_ids, tvfg);
        if swap_edges.is_empty() {
            continue;
        }
        let entry = by_actor
            .entry(actor)
            .or_insert_with(|| (BTreeSet::new(), primitive.scope_id));
        entry.0.extend(swap_edges);
    }

    for (actor, (mut edge_ids, fallback_scope)) in by_actor {
        if edge_ids.len() < 3 {
            continue;
        }
        if route_edge_set_exists(primitives, &edge_ids) {
            continue;
        }
        let ordered = ordered_edges_for(&edge_ids, tvfg);
        if let Some(route) = build_transaction_route_for_actor(
            *next_id,
            actor,
            edge_ids.clone(),
            tvfg,
            scopes,
            fallback_scope,
        ) {
            *next_id = next_id.saturating_add(1);
            absorb_route_sources(primitives, &route);
            primitives.push(route);
            continue;
        }

        let chain = longest_swap_chain_for_actor(&ordered, actor, tvfg);
        if chain.len() < 3 {
            continue;
        }
        edge_ids = chain.iter().copied().collect();
        if route_edge_set_exists(primitives, &edge_ids) {
            continue;
        }
        if let Some(route) = build_transaction_route_for_actor(
            *next_id,
            actor,
            edge_ids,
            tvfg,
            scopes,
            fallback_scope,
        ) {
            *next_id = next_id.saturating_add(1);
            absorb_route_sources(primitives, &route);
            primitives.push(route);
        }
    }
}

fn merge_orphan_exchange_legs_into_routes(
    primitives: &mut Vec<StructuralPrimitive>,
    next_id: &mut u32,
    tvfg: &TVFG,
    scopes: &ScopeTree,
) {
    let mut iterations = 0u32;
    loop {
        iterations = iterations.saturating_add(1);
        // #region agent log
        if iterations == 1 || iterations % 100 == 0 {
            use crate::agent_debug;
            agent_debug::log(
                "H2",
                "route_synthesis.rs:merge_orphan_exchange_legs_into_routes",
                "merge loop iteration",
                serde_json::json!({
                    "iterations": iterations,
                    "route_count": primitives.iter().filter(|p| p.kind == StructuralPrimitiveKind::TransactionRoute).count(),
                    "leg_count": primitives.iter().filter(|p| p.kind == StructuralPrimitiveKind::ExchangeLeg).count(),
                }),
            );
        }
        // #endregion
        let routes: Vec<_> = primitives
            .iter()
            .filter(|primitive| primitive.kind == StructuralPrimitiveKind::TransactionRoute)
            .cloned()
            .collect();
        let legs: Vec<_> = primitives
            .iter()
            .filter(|primitive| primitive.kind == StructuralPrimitiveKind::ExchangeLeg)
            .cloned()
            .collect();
        let mut merged_route = None;

        'outer: for route in &routes {
            let Some(actor) = route.actor else {
                continue;
            };
            for leg in &legs {
                if leg.actor != Some(actor) || leg.edge_ids.is_subset(&route.edge_ids) {
                    continue;
                }
                let mut edge_ids = route.edge_ids.clone();
                edge_ids.extend(leg.edge_ids.iter().copied());
                if edge_ids.len() == route.edge_ids.len()
                    || route_edge_set_exists(primitives, &edge_ids)
                {
                    continue;
                }
                if let Some(route) = build_transaction_route_for_actor(
                    *next_id,
                    actor,
                    edge_ids,
                    tvfg,
                    scopes,
                    route.scope_id,
                ) {
                    merged_route = Some((route, leg.id));
                    break 'outer;
                }
            }
        }

        let Some((route, absorbed_leg_id)) = merged_route else {
            break;
        };
        primitives.retain(|primitive| {
            primitive.id != absorbed_leg_id
                && !(primitive.kind == StructuralPrimitiveKind::TransactionRoute
                    && primitive.actor == route.actor
                    && primitive.edge_ids.is_subset(&route.edge_ids))
        });
        *next_id = next_id.saturating_add(1);
        absorb_route_sources(primitives, &route);
        primitives.push(route);
    }
}

fn is_swap_source_primitive(kind: StructuralPrimitiveKind) -> bool {
    matches!(
        kind,
        StructuralPrimitiveKind::ExchangeLeg
            | StructuralPrimitiveKind::AmbiguousClosedSystem
            | StructuralPrimitiveKind::MultiHopRoute
            | StructuralPrimitiveKind::LinearFlow
            | StructuralPrimitiveKind::ClosedCycle
            | StructuralPrimitiveKind::ProfitableClosedCycle
    )
}

fn route_edge_set_exists(primitives: &[StructuralPrimitive], edge_ids: &BTreeSet<EdgeId>) -> bool {
    primitives
        .iter()
        .any(|primitive| is_route_like_kind(primitive.kind) && primitive.edge_ids == *edge_ids)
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

fn swap_edges_in_set(edge_ids: &BTreeSet<EdgeId>, tvfg: &TVFG) -> BTreeSet<EdgeId> {
    edge_ids
        .iter()
        .copied()
        .filter(|edge_id| is_swap_route_edge(&tvfg.edges[*edge_id as usize]))
        .collect()
}

fn is_swap_route_edge(edge: &crate::l2_ledger::tvfg::Edge) -> bool {
    !edge.mint
        && !edge.burn
        && !edge.provenance.origin_uncertain
        && edge.asset_kind != AssetKind::Native
}

fn build_transaction_route_for_actor(
    id: u32,
    actor: Address,
    edge_ids: BTreeSet<EdgeId>,
    tvfg: &TVFG,
    scopes: &ScopeTree,
    fallback_scope: u32,
) -> Option<StructuralPrimitive> {
    let ordered_edges = ordered_edges_for(&edge_ids, tvfg);
    if ordered_edges.len() < 3 || !ordered_by_execution(&ordered_edges, tvfg) {
        return None;
    }
    let lanes = lanes_for_edges(&ordered_edges, tvfg);
    if lanes.len() < 2 {
        return None;
    }
    let participants = participants_for_edges(&ordered_edges, tvfg);
    let net_deltas = net_deltas_for_edges(&ordered_edges, &participants, tvfg);
    let Some(&actor_node) = tvfg.by_address.get(&actor) else {
        return None;
    };
    if !actor_swap_route_neutral(actor_node, &ordered_edges, &net_deltas, tvfg)
        && !intermediate_lane_neutrality(&ordered_edges, &net_deltas, tvfg)
    {
        return None;
    }

    let edge_list: Vec<EdgeId> = edge_ids.iter().copied().collect();
    let scope_id = scope_id_for_edges(&edge_list, scopes, fallback_scope);
    let scope = scopes.scopes.get(&scope_id)?;

    Some(StructuralPrimitive {
        id,
        kind: StructuralPrimitiveKind::TransactionRoute,
        scope_id,
        actor: Some(actor),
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

fn actor_swap_route_neutral(
    actor_node: NodeId,
    ordered_edges: &[EdgeId],
    net_deltas: &BTreeMap<NodeId, BTreeMap<LaneId, alloy_primitives::I256>>,
    tvfg: &TVFG,
) -> bool {
    let Some(first_id) = ordered_edges.first() else {
        return false;
    };
    let Some(last_id) = ordered_edges.last() else {
        return false;
    };
    let first_lane = tvfg.edges[*first_id as usize].asset;
    let last_lane = tvfg.edges[*last_id as usize].asset;
    let Some(delta_by_lane) = net_deltas.get(&actor_node) else {
        return false;
    };
    delta_by_lane
        .iter()
        .all(|(lane, delta)| *lane == first_lane || *lane == last_lane || delta.is_zero())
}

fn longest_swap_chain_for_actor(
    sorted_edges: &[EdgeId],
    actor: Address,
    tvfg: &TVFG,
) -> Vec<EdgeId> {
    let actor_node = tvfg.by_address.get(&actor).copied();
    let mut best = Vec::new();
    for start in 0..sorted_edges.len() {
        let mut path = vec![sorted_edges[start]];
        for next in &sorted_edges[(start + 1)..] {
            if swap_edges_chain(&path, *next, actor_node, tvfg) {
                path.push(*next);
            }
        }
        if path.len() >= 3 && path.len() > best.len() {
            best = path;
        }
    }
    best
}

fn swap_edges_chain(
    path: &[EdgeId],
    next: EdgeId,
    actor_node: Option<NodeId>,
    tvfg: &TVFG,
) -> bool {
    let Some(&last_id) = path.last() else {
        return false;
    };
    let last = &tvfg.edges[last_id as usize];
    let next_edge = &tvfg.edges[next as usize];
    if last.provenance.execution_index >= next_edge.provenance.execution_index {
        return false;
    }
    if last.to == next_edge.from {
        let mut merged = path.to_vec();
        merged.push(next);
        return path_bridge_neutral(&merged, last.to, last.asset, tvfg);
    }
    if let Some(actor) = actor_node {
        if last.to == actor && next_edge.from == actor {
            return true;
        }
    }
    false
}

fn path_bridge_neutral(path: &[EdgeId], bridge: NodeId, bridge_lane: LaneId, tvfg: &TVFG) -> bool {
    let participants = participants_for_edges(path, tvfg);
    let net_deltas = net_deltas_for_edges(path, &participants, tvfg);
    net_deltas
        .get(&bridge)
        .and_then(|lanes| lanes.get(&bridge_lane))
        .copied()
        .unwrap_or(alloy_primitives::I256::ZERO)
        .is_zero()
}
