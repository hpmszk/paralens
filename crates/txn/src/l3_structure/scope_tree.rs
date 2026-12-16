#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::primitives::{lanes_equivalent, StructuralPrimitiveId};

pub type ScopeId = u32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeTree {
    pub scopes: BTreeMap<ScopeId, FlowScope>,
    pub root: ScopeId,
    pub edge_to_leaf: BTreeMap<EdgeId, ScopeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowScope {
    pub id: ScopeId,
    pub kind: ScopeKind,
    pub parent: Option<ScopeId>,
    pub children: Vec<ScopeId>,
    pub frame_indices: BTreeSet<usize>,
    pub edge_ids: BTreeSet<EdgeId>,
    pub log_indices: BTreeSet<u32>,
    pub actor_candidates: Vec<Address>,
    pub operator_candidates: Vec<Address>,
    pub status: ScopeStatus,
    pub evidence: Vec<EvidenceRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    WholeTransaction,
    FrameSubtree {
        root: usize,
    },
    OrderedComponent {
        first_edge: EdgeId,
        last_edge: EdgeId,
    },
    ClosedValueSystem {
        primitive: Option<StructuralPrimitiveId>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeStatus {
    Established,
    Candidate,
    Refused {
        reason: crate::l3_structure::RefusalReason,
    },
}

#[must_use]
pub fn build_scope_tree(tvfg: &TVFG) -> ScopeTree {
    let mut tree = build_initial_scope_tree(tvfg);
    build_round_trip_envelope_scopes(tvfg, &mut tree);
    build_cross_frame_exchange_leg_scopes(tvfg, &mut tree);
    build_micro_exchange_leg_scopes(tvfg, &mut tree);
    build_actor_route_scopes(tvfg, &mut tree);
    build_closed_value_system_scopes(tvfg, &mut tree);
    tree
}

#[must_use]
pub fn build_initial_scope_tree(tvfg: &TVFG) -> ScopeTree {
    let mut scopes = BTreeMap::new();
    let root = 0;
    scopes.insert(
        root,
        FlowScope {
            id: root,
            kind: ScopeKind::WholeTransaction,
            parent: None,
            children: Vec::new(),
            frame_indices: tvfg
                .edges
                .iter()
                .filter_map(|edge| edge.provenance.frame_index)
                .collect(),
            edge_ids: BTreeSet::new(),
            log_indices: tvfg
                .edges
                .iter()
                .filter_map(|edge| edge.provenance.log_index)
                .collect(),
            actor_candidates: Vec::new(),
            operator_candidates: Vec::new(),
            status: ScopeStatus::Established,
            evidence: Vec::new(),
        },
    );

    let mut next_scope_id: ScopeId = 1;
    let mut frame_to_scope = BTreeMap::new();
    let mut frame_edges: BTreeMap<usize, BTreeSet<EdgeId>> = BTreeMap::new();
    for edge in &tvfg.edges {
        if let Some(frame_index) = edge.provenance.frame_index {
            frame_edges.entry(frame_index).or_default().insert(edge.id);
        }
    }
    for (frame_index, edge_ids) in &frame_edges {
        let scope_id = next_scope_id;
        next_scope_id += 1;
        frame_to_scope.insert(*frame_index, scope_id);
        scopes.insert(
            scope_id,
            FlowScope {
                id: scope_id,
                kind: ScopeKind::FrameSubtree { root: *frame_index },
                parent: Some(root),
                children: Vec::new(),
                frame_indices: BTreeSet::from([*frame_index]),
                edge_ids: edge_ids.clone(),
                log_indices: edge_ids
                    .iter()
                    .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.log_index)
                    .collect(),
                actor_candidates: actor_candidates(edge_ids, tvfg),
                operator_candidates: Vec::new(),
                status: ScopeStatus::Established,
                evidence: Vec::new(),
            },
        );
        scopes
            .get_mut(&root)
            .expect("root exists")
            .children
            .push(scope_id);
    }
    let mut edge_to_leaf = BTreeMap::new();
    for (frame_index, frame_scope_id) in &frame_to_scope {
        let Some(frame_scope) = scopes.get(frame_scope_id).cloned() else {
            continue;
        };
        let components = connected_components(&frame_scope.edge_ids, tvfg);
        let mut claimed = BTreeSet::new();
        for component in components {
            if component.len() < 2 {
                continue;
            }
            if component_is_contiguous(&component, &frame_scope.edge_ids, tvfg) {
                let first_edge = *component.iter().next().expect("non-empty component");
                let last_edge = *component.iter().next_back().expect("non-empty component");
                let scope_id = next_scope_id;
                next_scope_id += 1;
                scopes.insert(
                    scope_id,
                    FlowScope {
                        id: scope_id,
                        kind: ScopeKind::OrderedComponent {
                            first_edge,
                            last_edge,
                        },
                        parent: Some(*frame_scope_id),
                        children: Vec::new(),
                        frame_indices: BTreeSet::from([*frame_index]),
                        edge_ids: component.clone(),
                        log_indices: component
                            .iter()
                            .filter_map(|edge_id| {
                                tvfg.edges[*edge_id as usize].provenance.log_index
                            })
                            .collect(),
                        actor_candidates: actor_candidates(&component, tvfg),
                        operator_candidates: Vec::new(),
                        status: ScopeStatus::Established,
                        evidence: Vec::new(),
                    },
                );
                scopes
                    .get_mut(frame_scope_id)
                    .expect("frame scope exists")
                    .children
                    .push(scope_id);
                for edge_id in component {
                    claimed.insert(edge_id);
                    edge_to_leaf.insert(edge_id, scope_id);
                }
            } else {
                for edge_id in component {
                    let scope = scopes.get_mut(frame_scope_id).expect("frame scope exists");
                    scope.status = ScopeStatus::Candidate;
                    scope.evidence.push(EvidenceRef::Edge(edge_id));
                }
            }
        }
        let unclaimed: Vec<EdgeId> = frame_scope.edge_ids.difference(&claimed).copied().collect();
        for edge_id in unclaimed {
            edge_to_leaf.insert(edge_id, *frame_scope_id);
        }
        let scope = scopes.get_mut(frame_scope_id).expect("frame scope exists");
        scope.edge_ids = frame_scope.edge_ids.difference(&claimed).copied().collect();
    }

    for edge in &tvfg.edges {
        if edge.provenance.frame_index.is_none() {
            edge_to_leaf.insert(edge.id, root);
            scopes
                .get_mut(&root)
                .expect("root exists")
                .edge_ids
                .insert(edge.id);
        }
    }

    ScopeTree {
        scopes,
        root,
        edge_to_leaf,
    }
}

pub fn build_closed_value_system_scopes(tvfg: &TVFG, scopes: &mut ScopeTree) {
    let mut next_scope_id = scopes
        .scopes
        .keys()
        .next_back()
        .copied()
        .map_or(0, |id| id + 1);
    let claimed = closed_value_system_edges(scopes);

    for component in global_connected_components(tvfg) {
        if component.len() < 2
            || component.iter().any(|edge_id| claimed.contains(edge_id))
            || !spans_multiple_current_leaves(&component, scopes)
        {
            continue;
        }
        if !closed_value_system_component(&component, tvfg) {
            continue;
        }

        let scope_id = next_scope_id;
        next_scope_id += 1;
        let frame_indices = component
            .iter()
            .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.frame_index)
            .collect();
        let log_indices = component
            .iter()
            .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.log_index)
            .collect();
        let actor_candidates = actor_candidates(&component, tvfg);
        let evidence = component.iter().copied().map(EvidenceRef::Edge).collect();

        // A ClosedValueSystem is a transaction-level structural scope: all edges touching the
        // component's participant/lane boundary are inside the component, so motif detection can
        // reason across call-frame boundaries without inventing protocol semantics.
        scopes.scopes.insert(
            scope_id,
            FlowScope {
                id: scope_id,
                kind: ScopeKind::ClosedValueSystem { primitive: None },
                parent: Some(scopes.root),
                children: Vec::new(),
                frame_indices,
                edge_ids: component.clone(),
                log_indices,
                actor_candidates,
                operator_candidates: Vec::new(),
                status: ScopeStatus::Established,
                evidence,
            },
        );
        scopes
            .scopes
            .get_mut(&scopes.root)
            .expect("root exists")
            .children
            .push(scope_id);

        for edge_id in component {
            if let Some(old_leaf) = scopes.edge_to_leaf.insert(edge_id, scope_id) {
                if let Some(scope) = scopes.scopes.get_mut(&old_leaf) {
                    scope.edge_ids.remove(&edge_id);
                }
            }
        }
    }
}

fn build_round_trip_envelope_scopes(tvfg: &TVFG, scopes: &mut ScopeTree) {
    let mut next_scope_id = scopes
        .scopes
        .keys()
        .next_back()
        .copied()
        .map_or(0, |id| id + 1);

    let mut claimed = BTreeSet::new();
    for component in round_trip_envelope_components(tvfg) {
        if component.iter().any(|edge_id| claimed.contains(edge_id)) {
            continue;
        }

        let scope_id = next_scope_id;
        next_scope_id += 1;
        let frame_indices = component
            .iter()
            .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.frame_index)
            .collect();
        let log_indices = component
            .iter()
            .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.log_index)
            .collect();
        let actor_candidates = actor_candidates(&component, tvfg);
        let evidence = component.iter().copied().map(EvidenceRef::Edge).collect();

        scopes.scopes.insert(
            scope_id,
            FlowScope {
                id: scope_id,
                kind: ScopeKind::ClosedValueSystem { primitive: None },
                parent: Some(scopes.root),
                children: Vec::new(),
                frame_indices,
                edge_ids: component.clone(),
                log_indices,
                actor_candidates,
                operator_candidates: Vec::new(),
                status: ScopeStatus::Established,
                evidence,
            },
        );
        scopes
            .scopes
            .get_mut(&scopes.root)
            .expect("root exists")
            .children
            .push(scope_id);

        for edge_id in &component {
            claimed.insert(*edge_id);
            if let Some(old_leaf) = scopes.edge_to_leaf.insert(*edge_id, scope_id) {
                if let Some(scope) = scopes.scopes.get_mut(&old_leaf) {
                    scope.edge_ids.remove(edge_id);
                }
            }
        }
    }
}

fn build_cross_frame_exchange_leg_scopes(tvfg: &TVFG, scopes: &mut ScopeTree) {
    let mut next_scope_id = scopes
        .scopes
        .keys()
        .next_back()
        .copied()
        .map_or(0, |id| id + 1);

    let mut claimed = closed_value_system_edges(scopes);
    let mut ordered_edges: Vec<_> = tvfg.edges.iter().collect();
    ordered_edges.sort_by_key(|edge| {
        (
            edge.provenance.execution_index,
            edge.provenance.frame_index.unwrap_or(usize::MAX),
            edge.provenance.log_index.unwrap_or(u32::MAX),
            edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
            edge.id,
        )
    });

    for borrow_index in 0..ordered_edges.len() {
        let borrow = ordered_edges[borrow_index];
        if claimed.contains(&borrow.id)
            || borrow.mint
            || borrow.burn
            || borrow.provenance.origin_uncertain
        {
            continue;
        }
        for repay in &ordered_edges[(borrow_index + 1)..] {
            let across_frames = matches!(
                (borrow.provenance.frame_index, repay.provenance.frame_index),
                (Some(borrow_frame), Some(repay_frame)) if borrow_frame != repay_frame
            );
            if claimed.contains(&repay.id)
                || repay.mint
                || repay.burn
                || repay.provenance.origin_uncertain
                || borrow.provenance.execution_index >= repay.provenance.execution_index
                || !across_frames
                || borrow.from != repay.to
                || borrow.to != repay.from
                || borrow.asset == repay.asset
            {
                continue;
            }

            let component = BTreeSet::from([borrow.id, repay.id]);
            if !spans_multiple_current_leaves(&component, scopes)
                || !exchange_leg_edge_closed(&component, tvfg)
                || belongs_to_larger_closed_cycle(&component, tvfg)
            {
                continue;
            }

            let scope_id = next_scope_id;
            next_scope_id += 1;
            let frame_indices = component
                .iter()
                .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.frame_index)
                .collect();
            let log_indices = component
                .iter()
                .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.log_index)
                .collect();
            let actor_candidates = actor_candidates(&component, tvfg);
            let evidence = component.iter().copied().map(EvidenceRef::Edge).collect();

            scopes.scopes.insert(
                scope_id,
                FlowScope {
                    id: scope_id,
                    kind: ScopeKind::ClosedValueSystem { primitive: None },
                    parent: Some(scopes.root),
                    children: Vec::new(),
                    frame_indices,
                    edge_ids: component.clone(),
                    log_indices,
                    actor_candidates,
                    operator_candidates: Vec::new(),
                    status: ScopeStatus::Established,
                    evidence,
                },
            );
            scopes
                .scopes
                .get_mut(&scopes.root)
                .expect("root exists")
                .children
                .push(scope_id);

            for edge_id in &component {
                claimed.insert(*edge_id);
                if let Some(old_leaf) = scopes.edge_to_leaf.insert(*edge_id, scope_id) {
                    if let Some(scope) = scopes.scopes.get_mut(&old_leaf) {
                        scope.edge_ids.remove(edge_id);
                    }
                }
            }
            break;
        }
    }
}

fn build_micro_exchange_leg_scopes(tvfg: &TVFG, scopes: &mut ScopeTree) {
    let mut next_scope_id = scopes
        .scopes
        .keys()
        .next_back()
        .copied()
        .map_or(0, |id| id + 1);

    let mut claimed = closed_value_system_edges(scopes);
    let mut ordered_edges: Vec<_> = tvfg.edges.iter().collect();
    ordered_edges.sort_by_key(|edge| {
        (
            edge.provenance.execution_index,
            edge.provenance.frame_index.unwrap_or(usize::MAX),
            edge.provenance.log_index.unwrap_or(u32::MAX),
            edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
            edge.id,
        )
    });

    for input_index in 0..ordered_edges.len() {
        let input = ordered_edges[input_index];
        if claimed.contains(&input.id)
            || input.mint
            || input.burn
            || input.provenance.origin_uncertain
        {
            continue;
        }

        for output in &ordered_edges[(input_index + 1)..] {
            if claimed.contains(&output.id)
                || output.mint
                || output.burn
                || output.provenance.origin_uncertain
                || input.asset == output.asset
                || input.from != output.to
                || input.to != output.from
            {
                continue;
            }

            let component = BTreeSet::from([input.id, output.id]);
            if !spans_multiple_current_leaves(&component, scopes)
                || !exchange_leg_edge_closed(&component, tvfg)
                || belongs_to_larger_closed_cycle(&component, tvfg)
            {
                continue;
            }

            let scope_id = next_scope_id;
            next_scope_id += 1;
            let frame_indices = component
                .iter()
                .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.frame_index)
                .collect();
            let log_indices = component
                .iter()
                .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.log_index)
                .collect();
            let actor_candidates = actor_candidates(&component, tvfg);
            let evidence = component.iter().copied().map(EvidenceRef::Edge).collect();

            scopes.scopes.insert(
                scope_id,
                FlowScope {
                    id: scope_id,
                    kind: ScopeKind::ClosedValueSystem { primitive: None },
                    parent: Some(scopes.root),
                    children: Vec::new(),
                    frame_indices,
                    edge_ids: component.clone(),
                    log_indices,
                    actor_candidates,
                    operator_candidates: Vec::new(),
                    status: ScopeStatus::Established,
                    evidence,
                },
            );
            scopes
                .scopes
                .get_mut(&scopes.root)
                .expect("root exists")
                .children
                .push(scope_id);

            for edge_id in &component {
                claimed.insert(*edge_id);
                if let Some(old_leaf) = scopes.edge_to_leaf.insert(*edge_id, scope_id) {
                    if let Some(scope) = scopes.scopes.get_mut(&old_leaf) {
                        scope.edge_ids.remove(edge_id);
                    }
                }
            }
            break;
        }
    }
}

fn build_actor_route_scopes(tvfg: &TVFG, scopes: &mut ScopeTree) {
    let mut next_scope_id = scopes
        .scopes
        .keys()
        .next_back()
        .copied()
        .map_or(0, |id| id + 1);
    let mut claimed = closed_value_system_edges(scopes);

    let mut by_actor: BTreeMap<NodeId, BTreeSet<EdgeId>> = BTreeMap::new();
    for edge in &tvfg.edges {
        if claimed.contains(&edge.id) {
            continue;
        }
        for node in [edge.from, edge.to] {
            if node != tvfg.mint_source && node != tvfg.burn_sink {
                by_actor.entry(node).or_default().insert(edge.id);
            }
        }
    }

    let all_available: BTreeSet<EdgeId> = tvfg
        .edges
        .iter()
        .filter(|edge| !claimed.contains(&edge.id))
        .map(|edge| edge.id)
        .collect();

    let mut candidates: Vec<(u32, BTreeSet<EdgeId>)> = by_actor
        .into_values()
        .filter(|component| component.len() >= 4)
        .filter(|component| component_is_contiguous(component, &all_available, tvfg))
        .filter_map(|component| {
            let first_execution = component
                .iter()
                .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
                .min()?;
            Some((first_execution, component))
        })
        .collect();
    candidates.sort_by_key(|(first_execution, component)| (*first_execution, component.len()));

    for (_, component) in candidates {
        if component.iter().any(|edge_id| claimed.contains(edge_id)) {
            continue;
        }

        let scope_id = next_scope_id;
        next_scope_id += 1;
        let frame_indices = component
            .iter()
            .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.frame_index)
            .collect();
        let log_indices = component
            .iter()
            .filter_map(|edge_id| tvfg.edges[*edge_id as usize].provenance.log_index)
            .collect();
        let actor_candidates = actor_candidates(&component, tvfg);
        let evidence = component.iter().copied().map(EvidenceRef::Edge).collect();

        scopes.scopes.insert(
            scope_id,
            FlowScope {
                id: scope_id,
                kind: ScopeKind::ClosedValueSystem { primitive: None },
                parent: Some(scopes.root),
                children: Vec::new(),
                frame_indices,
                edge_ids: component.clone(),
                log_indices,
                actor_candidates,
                operator_candidates: Vec::new(),
                status: ScopeStatus::Established,
                evidence,
            },
        );
        scopes
            .scopes
            .get_mut(&scopes.root)
            .expect("root exists")
            .children
            .push(scope_id);

        for edge_id in &component {
            claimed.insert(*edge_id);
            if let Some(old_leaf) = scopes.edge_to_leaf.insert(*edge_id, scope_id) {
                if let Some(scope) = scopes.scopes.get_mut(&old_leaf) {
                    scope.edge_ids.remove(edge_id);
                }
            }
        }
    }
}

fn closed_value_system_edges(scopes: &ScopeTree) -> BTreeSet<EdgeId> {
    scopes
        .scopes
        .values()
        .filter(|scope| matches!(scope.kind, ScopeKind::ClosedValueSystem { .. }))
        .flat_map(|scope| scope.edge_ids.iter().copied())
        .collect()
}

fn round_trip_envelope_components(tvfg: &TVFG) -> Vec<BTreeSet<EdgeId>> {
    let mut ordered_edges: Vec<_> = tvfg.edges.iter().collect();
    ordered_edges.sort_by_key(|edge| {
        (
            edge.provenance.execution_index,
            edge.provenance.frame_index.unwrap_or(usize::MAX),
            edge.provenance.log_index.unwrap_or(u32::MAX),
            edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
            edge.id,
        )
    });

    let mut candidates = Vec::new();
    for borrow_index in 0..ordered_edges.len() {
        let borrow = ordered_edges[borrow_index];
        if borrow.provenance.origin_uncertain {
            continue;
        }
        for repay in ordered_edges[(borrow_index + 1)..].iter().rev() {
            if repay.provenance.origin_uncertain
                || borrow.asset != repay.asset
                || borrow.from != repay.to
                || borrow.to != repay.from
                || repay.amount < borrow.amount
            {
                continue;
            }

            let min_execution = borrow.provenance.execution_index;
            let max_execution = repay.provenance.execution_index;
            let component: BTreeSet<EdgeId> = ordered_edges
                .iter()
                .filter(|edge| {
                    let execution = edge.provenance.execution_index;
                    execution >= min_execution && execution <= max_execution
                })
                .map(|edge| edge.id)
                .collect();

            if provider_delta_non_negative(borrow.from, borrow.asset, &component, tvfg) {
                candidates.push(component);
            }
            break;
        }
    }

    candidates.sort_by_key(|component| {
        let first = component
            .iter()
            .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
            .min()
            .unwrap_or(u32::MAX);
        let last = component
            .iter()
            .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
            .max()
            .unwrap_or(0);
        (first, std::cmp::Reverse(last))
    });

    let mut outermost = Vec::new();
    for candidate in candidates {
        if outermost
            .iter()
            .any(|existing: &BTreeSet<EdgeId>| candidate.is_subset(existing))
        {
            continue;
        }
        outermost.push(candidate);
    }
    outermost
}

fn provider_delta_non_negative(
    provider: NodeId,
    lane: LaneId,
    edge_ids: &BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> bool {
    let mut delta = alloy_primitives::I256::ZERO;
    for edge_id in edge_ids {
        let edge = &tvfg.edges[*edge_id as usize];
        if edge.asset != lane {
            continue;
        }
        let signed = alloy_primitives::I256::try_from(edge.amount).expect("amount fits i256");
        if edge.from == provider {
            delta -= signed;
        }
        if edge.to == provider {
            delta += signed;
        }
    }
    !delta.is_negative()
}

fn actor_candidates(edge_ids: &BTreeSet<EdgeId>, tvfg: &TVFG) -> Vec<Address> {
    let mut candidates: BTreeSet<Address> = BTreeSet::new();
    for edge_id in edge_ids {
        let edge = &tvfg.edges[*edge_id as usize];
        if edge.from != tvfg.mint_source {
            candidates.insert(tvfg.nodes[&edge.from].address);
        }
        if edge.to != tvfg.burn_sink {
            candidates.insert(tvfg.nodes[&edge.to].address);
        }
    }
    candidates.into_iter().collect()
}

fn connected_components(edge_ids: &BTreeSet<EdgeId>, tvfg: &TVFG) -> Vec<BTreeSet<EdgeId>> {
    let mut adjacency: BTreeMap<EdgeId, BTreeSet<EdgeId>> = BTreeMap::new();
    let mut index: BTreeMap<(NodeId, alloy_primitives::B256), BTreeSet<EdgeId>> = BTreeMap::new();
    for edge_id in edge_ids {
        let edge = &tvfg.edges[*edge_id as usize];
        index
            .entry((edge.from, edge.asset))
            .or_default()
            .insert(*edge_id);
        index
            .entry((edge.to, edge.asset))
            .or_default()
            .insert(*edge_id);
    }
    for peers in index.values() {
        for edge_id in peers {
            adjacency
                .entry(*edge_id)
                .or_default()
                .extend(peers.iter().copied());
        }
    }

    let mut seen = BTreeSet::new();
    let mut components = Vec::new();
    for edge_id in edge_ids {
        if seen.contains(edge_id) {
            continue;
        }
        let mut stack = vec![*edge_id];
        let mut component = BTreeSet::new();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            component.insert(current);
            if let Some(next) = adjacency.get(&current) {
                for neighbor in next {
                    if !seen.contains(neighbor) {
                        stack.push(*neighbor);
                    }
                }
            }
        }
        components.push(component);
    }
    components.sort_by_key(|component| *component.iter().next().expect("non-empty"));
    components
}

fn global_connected_components(tvfg: &TVFG) -> Vec<BTreeSet<EdgeId>> {
    let mut adjacency: BTreeMap<EdgeId, BTreeSet<EdgeId>> = BTreeMap::new();
    let mut by_participant_lane: BTreeMap<(NodeId, LaneId), BTreeSet<EdgeId>> = BTreeMap::new();

    for edge in &tvfg.edges {
        adjacency.entry(edge.id).or_default();
        for node in [edge.from, edge.to] {
            by_participant_lane
                .entry((node, edge.asset))
                .or_default()
                .insert(edge.id);
        }
    }

    for peers in by_participant_lane.values() {
        for edge_id in peers {
            adjacency
                .entry(*edge_id)
                .or_default()
                .extend(peers.iter().copied());
        }
    }

    let all_edges: BTreeSet<EdgeId> = tvfg.edges.iter().map(|edge| edge.id).collect();
    components_from_adjacency(&all_edges, &adjacency)
}

fn belongs_to_larger_closed_cycle(component: &BTreeSet<EdgeId>, tvfg: &TVFG) -> bool {
    for candidate in global_connected_components(tvfg) {
        if larger_component_is_closed_cycle(component, &candidate, tvfg) {
            return true;
        }
    }

    let mut participant_nodes = BTreeSet::new();
    for edge_id in component {
        let edge = &tvfg.edges[*edge_id as usize];
        participant_nodes.insert(edge.from);
        participant_nodes.insert(edge.to);
    }
    for participant in participant_nodes {
        if participant == tvfg.mint_source || participant == tvfg.burn_sink {
            continue;
        }
        let candidate: BTreeSet<EdgeId> = tvfg
            .edges
            .iter()
            .filter(|edge| edge.from == participant || edge.to == participant)
            .map(|edge| edge.id)
            .collect();
        if larger_component_is_closed_cycle(component, &candidate, tvfg) {
            return true;
        }
    }
    false
}

fn larger_component_is_closed_cycle(
    component: &BTreeSet<EdgeId>,
    candidate: &BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> bool {
    if candidate.len() <= component.len() || !component.is_subset(candidate) {
        return false;
    }
    if !closed_value_system_component(candidate, tvfg) {
        return false;
    }
    let mut ordered: Vec<_> = candidate.iter().copied().collect();
    ordered.sort_by_key(|edge_id| {
        let edge = &tvfg.edges[*edge_id as usize];
        (
            edge.provenance.execution_index,
            edge.provenance.frame_index.unwrap_or(usize::MAX),
            edge.provenance.log_index.unwrap_or(u32::MAX),
            edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
            edge.id,
        )
    });
    let lanes: BTreeSet<LaneId> = ordered
        .iter()
        .map(|edge_id| tvfg.edges[*edge_id as usize].asset)
        .collect();
    if lanes.len() >= 2 {
        let first_lane = tvfg.edges[*ordered.first().expect("non-empty") as usize].asset;
        let last_lane = tvfg.edges[*ordered.last().expect("non-empty") as usize].asset;
        if lanes_equivalent(first_lane, last_lane) {
            return true;
        }
    }
    false
}

fn components_from_adjacency(
    edge_ids: &BTreeSet<EdgeId>,
    adjacency: &BTreeMap<EdgeId, BTreeSet<EdgeId>>,
) -> Vec<BTreeSet<EdgeId>> {
    let mut seen = BTreeSet::new();
    let mut components = Vec::new();
    for edge_id in edge_ids {
        if seen.contains(edge_id) {
            continue;
        }
        let mut stack = vec![*edge_id];
        let mut component = BTreeSet::new();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            component.insert(current);
            if let Some(next) = adjacency.get(&current) {
                for neighbor in next {
                    if !seen.contains(neighbor) {
                        stack.push(*neighbor);
                    }
                }
            }
        }
        components.push(component);
    }
    components.sort_by_key(|component| *component.iter().next().expect("non-empty"));
    components
}

fn spans_multiple_current_leaves(component: &BTreeSet<EdgeId>, scopes: &ScopeTree) -> bool {
    let leaves: BTreeSet<ScopeId> = component
        .iter()
        .filter_map(|edge_id| scopes.edge_to_leaf.get(edge_id).copied())
        .collect();
    leaves.len() > 1
}

fn closed_value_system_component(component: &BTreeSet<EdgeId>, tvfg: &TVFG) -> bool {
    let mut participants = BTreeSet::new();
    let mut lanes = BTreeSet::new();
    for edge_id in component {
        let edge = &tvfg.edges[*edge_id as usize];
        if edge.mint || edge.burn || edge.from == tvfg.mint_source || edge.to == tvfg.burn_sink {
            return false;
        }
        participants.insert(edge.from);
        participants.insert(edge.to);
        lanes.insert(edge.asset);
    }

    for edge in &tvfg.edges {
        let touches_lane = lanes.contains(&edge.asset);
        let touches_participant =
            participants.contains(&edge.from) || participants.contains(&edge.to);
        if touches_lane && touches_participant && !component.contains(&edge.id) {
            return false;
        }
    }

    for lane in lanes {
        let mut sum = alloy_primitives::I256::ZERO;
        for edge_id in component {
            let edge = &tvfg.edges[*edge_id as usize];
            if edge.asset != lane {
                continue;
            }
            let signed = alloy_primitives::I256::try_from(edge.amount).expect("amount fits i256");
            if participants.contains(&edge.from) {
                sum -= signed;
            }
            if participants.contains(&edge.to) {
                sum += signed;
            }
        }
        if !sum.is_zero() {
            return false;
        }
    }
    true
}

fn exchange_leg_edge_closed(component: &BTreeSet<EdgeId>, tvfg: &TVFG) -> bool {
    if component.len() != 2 {
        return false;
    }
    let mut ordered: Vec<_> = component
        .iter()
        .map(|edge_id| &tvfg.edges[*edge_id as usize])
        .collect();
    ordered.sort_by_key(|edge| {
        (
            edge.provenance.execution_index,
            edge.provenance.frame_index.unwrap_or(usize::MAX),
            edge.provenance.log_index.unwrap_or(u32::MAX),
            edge.provenance.trace_raw_index.unwrap_or(u32::MAX),
            edge.id,
        )
    });
    let first = ordered[0];
    let second = ordered[1];
    !first.mint
        && !first.burn
        && !second.mint
        && !second.burn
        && first.asset != second.asset
        && first.from == second.to
        && first.to == second.from
        && first.provenance.execution_index < second.provenance.execution_index
}

fn component_is_contiguous(
    component: &BTreeSet<EdgeId>,
    frame_edges: &BTreeSet<EdgeId>,
    tvfg: &TVFG,
) -> bool {
    let Some(min_execution) = component
        .iter()
        .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
        .min()
    else {
        return true;
    };
    let Some(max_execution) = component
        .iter()
        .map(|edge_id| tvfg.edges[*edge_id as usize].provenance.execution_index)
        .max()
    else {
        return true;
    };

    for edge_id in frame_edges {
        let edge = &tvfg.edges[*edge_id as usize];
        let execution = edge.provenance.execution_index;
        if execution >= min_execution && execution <= max_execution && !component.contains(edge_id)
        {
            return false;
        }
    }
    true
}
