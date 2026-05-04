//! §10 — conduit / Identity traversal utilities (deterministic causal order).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use alloy_primitives::{Address, I256};

use crate::enrichment::TransferRef;
use crate::value_flow::tvfg::{Edge, LaneId, NodeId, Role, TransactionValueFlow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraversalPolicy {
    ConduitIdentityOnly,
    AllowCounterpartyIntermediates,
}

#[derive(Default)]
struct ConduitTrail {
    found: bool,
    refs: BTreeSet<TransferRef>,
}

#[derive(Clone, Copy)]
struct BackPtr {
    previous: NodeId,
    witness: TransferRef,
}

#[must_use]
pub fn path_exists_through_conduits(
    tvfg: &TransactionValueFlow,
    start: NodeId,
    end: NodeId,
    asset: LaneId,
) -> bool {
    path_exists_with_policy(
        tvfg,
        start,
        end,
        asset,
        TraversalPolicy::ConduitIdentityOnly,
    )
}

#[must_use]
pub fn path_exists_with_policy(
    tvfg: &TransactionValueFlow,
    start: NodeId,
    end: NodeId,
    asset: LaneId,
    policy: TraversalPolicy,
) -> bool {
    search(tvfg, start, end, asset, false, policy).found
}

#[must_use]
pub fn collect_path_transfer_refs_pairwise(
    tvfg: &TransactionValueFlow,
    actor: NodeId,
    counterparty: NodeId,
    asset_out: LaneId,
    asset_in: LaneId,
) -> BTreeSet<TransferRef> {
    let mut refs = search(
        tvfg,
        actor,
        counterparty,
        asset_out,
        true,
        TraversalPolicy::AllowCounterpartyIntermediates,
    )
    .refs;
    refs.extend(
        search(
            tvfg,
            counterparty,
            actor,
            asset_in,
            true,
            TraversalPolicy::AllowCounterpartyIntermediates,
        )
        .refs,
    );
    refs
}

/// Back-compat alias for the complete residual view.
#[must_use]
pub fn residual_deltas_stub(tvfg: &TransactionValueFlow) -> Vec<(Address, LaneId, I256)> {
    residual_deltas(tvfg)
}

#[must_use]
pub fn residual_deltas(tvfg: &TransactionValueFlow) -> Vec<(Address, LaneId, I256)> {
    tvfg.nodes
        .values()
        .flat_map(|node| {
            node.delta.iter().filter_map(move |(lane, delta)| {
                (!delta.is_zero()).then(|| (node.canonical_address, *lane, *delta))
            })
        })
        .collect()
}

fn intermediate_allowed(
    tvfg: &TransactionValueFlow,
    node: NodeId,
    goal: NodeId,
    policy: TraversalPolicy,
) -> bool {
    if node == goal {
        return true;
    }
    let rs = &tvfg.nodes[&node].roles;
    rs.contains(&Role::Conduit)
        || rs.contains(&Role::Identity)
        || (policy == TraversalPolicy::AllowCounterpartyIntermediates
            && rs.contains(&Role::Counterparty))
}

fn ordered_successors(
    tvfg: &TransactionValueFlow,
    node: NodeId,
    asset: LaneId,
    postfix: usize,
) -> Vec<&Edge> {
    let mut out: Vec<&Edge> = tvfg.nodes[&node]
        .outbound_edges
        .iter()
        .filter_map(|&edge_id| {
            let idx = usize::try_from(edge_id).ok()?;
            let edge = tvfg.edges.get(idx)?;
            (edge.asset == asset && edge.frame_index >= postfix).then_some(edge)
        })
        .collect();
    out.sort_by(|lhs, rhs| {
        lhs.frame_index
            .cmp(&rhs.frame_index)
            .then_with(|| lhs.transfer_ref.cmp(&rhs.transfer_ref))
    });
    out
}

fn rewind(
    back: &BTreeMap<NodeId, BackPtr>,
    start: NodeId,
    mut cursor: NodeId,
) -> BTreeSet<TransferRef> {
    let mut refs = BTreeSet::new();
    while cursor != start {
        let hop = match back.get(&cursor) {
            Some(value) => *value,
            None => break,
        };
        if hop.witness.0 != usize::MAX {
            refs.insert(hop.witness);
        }
        cursor = hop.previous;
    }
    refs
}

fn search(
    tvfg: &TransactionValueFlow,
    start: NodeId,
    end: NodeId,
    asset: LaneId,
    collect_refs: bool,
    policy: TraversalPolicy,
) -> ConduitTrail {
    if start == end {
        return ConduitTrail {
            found: true,
            refs: BTreeSet::new(),
        };
    }

    let mut postfix_best: BTreeMap<NodeId, usize> = BTreeMap::new();
    postfix_best.insert(start, 0);

    let mut deque: VecDeque<(NodeId, usize)> = VecDeque::from([(start, 0)]);

    let mut backtrack: BTreeMap<NodeId, BackPtr> = BTreeMap::new();
    backtrack.insert(
        start,
        BackPtr {
            previous: start,
            witness: TransferRef(usize::MAX),
        },
    );

    while let Some((current, postfix)) = deque.pop_front() {
        match postfix_best.entry(current) {
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                if postfix > *slot.get() {
                    continue;
                }
                *slot.get_mut() = (*slot.get()).min(postfix);
            }
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(postfix);
            }
        }

        if current == end && collect_refs {
            return ConduitTrail {
                found: true,
                refs: rewind(&backtrack, start, end),
            };
        }

        if current == end && !collect_refs {
            return ConduitTrail {
                found: true,
                refs: BTreeSet::new(),
            };
        }

        let edges = ordered_successors(tvfg, current, asset, postfix);
        for edge in edges {
            let candidate = edge.to;
            if !intermediate_allowed(tvfg, candidate, end, policy) {
                continue;
            }

            let next_postfix = edge.frame_index;

            match postfix_best.get(&candidate).copied() {
                Some(existing) if next_postfix >= existing => continue,
                _ => {}
            }

            postfix_best.insert(candidate, next_postfix);
            backtrack.insert(
                candidate,
                BackPtr {
                    previous: current,
                    witness: edge.transfer_ref,
                },
            );
            deque.push_back((candidate, next_postfix));
        }
    }

    ConduitTrail {
        found: false,
        refs: BTreeSet::new(),
    }
}
