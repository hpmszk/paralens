//! Global cross-layer invariants (G1–G10 from `tests/docs/L3_TESTING.md` §0).
//!
//! These run on **every** corpus fixture, independent of its per-fixture
//! `expected.json`. They are the "a fix can never silently break what worked
//! before" backbone: a refactor that corrupts the ledger, drops an edge, or
//! mis-attributes a primitive trips here on every fixture at once.
//!
//! Confidently-universal invariants are enforced as hard failures. The
//! remainder (G2/G3/G7/G9) require semantics that legitimately vary across real
//! transactions (residual coverage, opaque events); they are intentionally not
//! enforced here yet and are tracked in `L3_TESTING.md`. Extend this file as the
//! engine tightens those guarantees — never loosen an enforced check to make a
//! new fixture pass; fix the engine or mark the fixture `pending`.

use std::collections::BTreeMap;

use alloy_primitives::{I256, U256};
use paralens_txn::analysis::TransactionAnalysis;
use paralens_txn::l3_structure::StructuralPrimitiveKind;

/// Assert all enforced global invariants for one analyzed transaction.
/// Panics with every violation found (not just the first) prefixed by `label`.
pub fn assert_global_invariants(a: &TransactionAnalysis, label: &str) {
    let mut v: Vec<String> = Vec::new();
    check_delta_bookkeeping(a, &mut v); // G1 + G6
    check_zero_value_excluded(a, &mut v); // G10
    check_primitive_actor_presence(a, &mut v); // G4
    check_ordered_edges(a, &mut v); // G5
    check_scope_edge_coverage(a, &mut v); // G8

    assert!(
        v.is_empty(),
        "[{label}] global invariant violations:\n  - {}",
        v.join("\n  - ")
    );
}

/// G1 (conservation) + G6 (delta sign): recompute every real node's per-lane
/// delta from the edge list and compare against the stored `Node.delta`, then
/// confirm conservation. Mirrors the engine's bookkeeping
/// (`l2_ledger/builder.rs`): the `mint_source`/`burn_sink` sentinels carry no
/// delta, and mint/burn are accounted via `total_minted`/`total_burned`. So the
/// spec's "non-mint, non-burn nodes" sum per lane must equal
/// `total_minted[lane] - total_burned[lane]`, not zero.
fn check_delta_bookkeeping(a: &TransactionAnalysis, v: &mut Vec<String>) {
    let tvfg = &a.tvfg;
    let (mint_source, burn_sink) = (tvfg.mint_source, tvfg.burn_sink);

    // recomputed[node][lane] = signed sum, applying the same sentinel guards
    // the builder uses (no delta on the mint/burn sentinels themselves).
    let mut recomputed: BTreeMap<u32, BTreeMap<alloy_primitives::B256, I256>> = BTreeMap::new();
    for edge in &tvfg.edges {
        let amt = match I256::try_from(edge.amount) {
            Ok(x) => x,
            Err(_) => {
                v.push(format!(
                    "G6: edge {} amount {} exceeds I256 range",
                    edge.id, edge.amount
                ));
                continue;
            }
        };
        if edge.from != mint_source {
            *recomputed
                .entry(edge.from)
                .or_default()
                .entry(edge.asset)
                .or_insert(I256::ZERO) -= amt;
        }
        if edge.to != burn_sink {
            *recomputed
                .entry(edge.to)
                .or_default()
                .entry(edge.asset)
                .or_insert(I256::ZERO) += amt;
        }
    }

    // G6: stored node deltas must equal recomputed deltas (sentinels excluded).
    for (node_id, node) in &tvfg.nodes {
        if *node_id == mint_source || *node_id == burn_sink {
            continue;
        }
        let empty = BTreeMap::new();
        let rec = recomputed.get(node_id).unwrap_or(&empty);
        for (lane, stored) in &node.delta {
            let got = rec.get(lane).copied().unwrap_or(I256::ZERO);
            if got != *stored {
                v.push(format!(
                    "G6: node {node_id} lane {lane:#x} stored delta {stored} != recomputed {got}"
                ));
            }
        }
        for (lane, got) in rec {
            if !node.delta.contains_key(lane) && *got != I256::ZERO {
                v.push(format!(
                    "G6: node {node_id} lane {lane:#x} recomputed {got} but absent from stored delta"
                ));
            }
        }
    }

    // G1: per-lane sum across non-sentinel nodes must equal net mint − burn.
    let mut lane_sums: BTreeMap<alloy_primitives::B256, I256> = BTreeMap::new();
    for (node_id, node) in &tvfg.nodes {
        if *node_id == mint_source || *node_id == burn_sink {
            continue;
        }
        for (lane, d) in &node.delta {
            *lane_sums.entry(*lane).or_insert(I256::ZERO) += *d;
        }
    }
    let lanes: std::collections::BTreeSet<alloy_primitives::B256> = lane_sums
        .keys()
        .copied()
        .chain(tvfg.total_minted.keys().copied())
        .chain(tvfg.total_burned.keys().copied())
        .collect();
    for lane in lanes {
        let sum = lane_sums.get(&lane).copied().unwrap_or(I256::ZERO);
        let minted = tvfg
            .total_minted
            .get(&lane)
            .and_then(|u| I256::try_from(*u).ok())
            .unwrap_or(I256::ZERO);
        let burned = tvfg
            .total_burned
            .get(&lane)
            .and_then(|u| I256::try_from(*u).ok())
            .unwrap_or(I256::ZERO);
        let expected = minted - burned;
        if sum != expected {
            v.push(format!(
                "G1: lane {lane:#x} conservation violated, net delta {sum} != minted-burned {expected}"
            ));
        }
    }
}

/// G10: no economic edge may carry `amount == 0`.
fn check_zero_value_excluded(a: &TransactionAnalysis, v: &mut Vec<String>) {
    for edge in &a.tvfg.edges {
        if edge.amount == U256::ZERO {
            v.push(format!("G10: edge {} has amount == 0", edge.id));
        }
    }
}

/// G4: every non-`Residual` primitive must have an attributed actor.
fn check_primitive_actor_presence(a: &TransactionAnalysis, v: &mut Vec<String>) {
    for p in &a.l3.primitives {
        if p.kind != StructuralPrimitiveKind::Residual && p.actor.is_none() {
            v.push(format!(
                "G4: primitive {:?} (kind {:?}) has no actor",
                p.id, p.kind
            ));
        }
    }
}

/// G5: each primitive's `ordered_edges` is a subset of its `edge_ids` and is
/// sorted by the edge's `execution_index`.
fn check_ordered_edges(a: &TransactionAnalysis, v: &mut Vec<String>) {
    let exec_index: BTreeMap<u32, u32> = a
        .tvfg
        .edges
        .iter()
        .map(|e| (e.id, e.provenance.execution_index))
        .collect();

    for p in &a.l3.primitives {
        let mut prev: Option<u32> = None;
        for eid in &p.ordered_edges {
            if !p.edge_ids.contains(eid) {
                v.push(format!(
                    "G5: primitive {:?} ordered edge {eid} not in edge_ids",
                    p.id
                ));
            }
            if let Some(ix) = exec_index.get(eid) {
                if let Some(prev_ix) = prev {
                    if *ix < prev_ix {
                        v.push(format!(
                            "G5: primitive {:?} ordered_edges not sorted by execution_index ({prev_ix} then {ix})",
                            p.id
                        ));
                    }
                }
                prev = Some(*ix);
            }
        }
    }
}

/// G8: every TVFG edge appears in exactly one leaf scope (`edge_to_leaf`).
fn check_scope_edge_coverage(a: &TransactionAnalysis, v: &mut Vec<String>) {
    let map = &a.l3.scopes.edge_to_leaf;
    for edge in &a.tvfg.edges {
        if !map.contains_key(&edge.id) {
            v.push(format!("G8: edge {} not mapped to any leaf scope", edge.id));
        }
    }
}
