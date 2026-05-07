#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{EdgeId, NodeId, TVFG};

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
