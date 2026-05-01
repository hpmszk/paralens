//! `AmbiguousFlow` and topology hash (`docs/motifs.md` §6.9).

use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};

use crate::execution_graph::cluster::{Cluster, TracePath};

use crate::motifs::actor_set::{actor_norm_tie, primary_l1_norm};
use crate::motifs::types::ClusterView;
use crate::motifs::types::{
    asset_canonical_bytes, keccak256_bytes, AmbiguityReason, ClusterSpan, TopologySignature,
    TopologicalMotif, TransferIndex, L4TransferView,
};

pub fn amount_bucket(amount: U256) -> u8 {
    if amount.is_zero() {
        return 0;
    }
    let bits = 256u32.saturating_sub(amount.leading_zeros() as u32);
    (bits.min(255)) as u8
}

pub fn compute_topology_signature(views: &[L4TransferView<'_>], actor: Address) -> TopologySignature {
    let mut role_assignments: BTreeMap<Address, u8> = BTreeMap::new();
    role_assignments.insert(Address::ZERO, 0x00);
    role_assignments.insert(actor, 0x01);
    let mut next_role: u8 = 0x02;

    let mut encoded: Vec<[u8; 34]> = Vec::with_capacity(views.len());
    for t in views {
        let mut entry = [0u8; 34];
        let rf = *role_assignments.entry(t.from_storage_owner()).or_insert_with(|| {
            let r = if next_role < 0x03 { next_role } else { 0x03 };
            next_role = next_role.saturating_add(1);
            r
        });
        let rt = *role_assignments.entry(t.to_storage_owner()).or_insert_with(|| {
            let r = if next_role < 0x03 { next_role } else { 0x03 };
            next_role = next_role.saturating_add(1);
            r
        });
        entry[0] = rf;
        entry[1] = rt;
        let ah = keccak256_bytes(&asset_canonical_bytes(&t.transfer.asset));
        entry[2..30].copy_from_slice(&ah.as_slice()[..28]);
        entry[30] = amount_bucket(t.transfer.amount);
        entry[31] = (t.mint_flag as u8) | ((t.burn_flag as u8) << 1);
        encoded.push(entry);
    }

    encoded.sort();

    let mut concat = Vec::new();
    for e in &encoded {
        concat.extend_from_slice(e);
    }
    let hash = keccak256_bytes(&concat);

    let n_in = views.iter().filter(|v| v.to_storage_owner() == actor).count();
    let n_out = views.iter().filter(|v| v.from_storage_owner() == actor).count();
    let n_mint = views.iter().filter(|v| v.mint_flag).count();
    let n_burn = views.iter().filter(|v| v.burn_flag).count();
    let shape_descriptor = format!("{n_in}_in:{n_out}_out:{n_mint}_mint:{n_burn}_burn");

    TopologySignature {
        hash,
        shape_descriptor,
    }
}

/// `AmbiguousFlow` with reason `RouterCollapse` (§7.3 — alongside other motifs).
pub fn build_router_collapse_ambiguous(
    cluster: &Cluster,
    view: &ClusterView<'_>,
    index: &TransferIndex<'_>,
) -> TopologicalMotif {
    let actor = view.actor_set.primary;
    let views: Vec<_> = cluster
        .transfer_refs
        .iter()
        .filter_map(|r| index.get(*r))
        .collect();
    let signature = compute_topology_signature(&views, actor);
    let mut asset_set = view.asset_in.keys().cloned().collect::<std::collections::BTreeSet<_>>();
    asset_set.extend(view.asset_out.keys().cloned());

    TopologicalMotif::AmbiguousFlow {
        span: ClusterSpan::Single(cluster.id),
        actor_set: view.actor_set.clone(),
        signature,
        reason: AmbiguityReason::RouterCollapse,
        participating_addresses: cluster.participating_addresses.clone(),
        asset_set,
        transfer_count: view.transfer_count(),
    }
}

pub fn build_ambiguous_flow(
    cluster: &Cluster,
    view: &ClusterView<'_>,
    index: &TransferIndex<'_>,
    cross_cluster_fragmentation: bool,
) -> TopologicalMotif {
    let actor = view.actor_set.primary;
    let views: Vec<_> = cluster
        .transfer_refs
        .iter()
        .filter_map(|r| index.get(*r))
        .collect();

    let signature = compute_topology_signature(&views, actor);

    let primary_norm = primary_l1_norm(cluster, index, actor);

    let reason = classify_ambiguity(
        cluster,
        view,
        index,
        cross_cluster_fragmentation,
        primary_norm,
    );

    if let AmbiguityReason::Other { context } = &reason {
        debug_assert!(!context.is_empty(), "I4.14: Other needs non-empty context");
    }

    let mut asset_set = view.asset_in.keys().cloned().collect::<std::collections::BTreeSet<_>>();
    asset_set.extend(view.asset_out.keys().cloned());

    TopologicalMotif::AmbiguousFlow {
        span: ClusterSpan::Single(cluster.id),
        actor_set: view.actor_set.clone(),
        signature,
        reason,
        participating_addresses: cluster.participating_addresses.clone(),
        asset_set,
        transfer_count: view.transfer_count(),
    }
}

fn classify_ambiguity(
    cluster: &Cluster,
    view: &ClusterView<'_>,
    index: &TransferIndex<'_>,
    cross_cluster_fragmentation: bool,
    primary_norm: U256,
) -> AmbiguityReason {
    if cross_cluster_fragmentation {
        return AmbiguityReason::CrossClusterFragmentation;
    }

    if reentrant_hook_collision(cluster, index) {
        return AmbiguityReason::ReentrantHookCollision;
    }

    if structural_gap(cluster, view) {
        let frame_span_size = cluster.frame_span.1.saturating_sub(cluster.frame_span.0);
        return AmbiguityReason::StructuralGap {
            frame_span_size,
            observed_transfers: view.transfer_count(),
        };
    }

    let cp_count = view.counterparties.len();
    if cp_count > 4 {
        return AmbiguityReason::RouterCollapse;
    }

    if cp_count > 1 {
        return AmbiguityReason::MultipleCounterparties;
    }

    if !view.mints.is_empty() && !view.burns.is_empty() {
        return AmbiguityReason::MintBurnCoexistence;
    }

    if view.transfer_count() == 1 {
        let v = view
            .from_primary
            .first()
            .copied()
            .or_else(|| view.to_primary.first().copied())
            .or_else(|| view.other.first().copied());
        if let Some(t) = v {
            if t.mint_flag || t.burn_flag {
                return AmbiguityReason::StandaloneMintBurn;
            }
        }
    }

    for (a, i) in &view.asset_in {
        if let Some(o) = view.asset_out.get(a) {
            if *i != *o {
                return AmbiguityReason::HiddenAccounting;
            }
        }
    }

    for a in view.asset_in.keys() {
        if view.asset_out.contains_key(a) {
            return AmbiguityReason::OverlappingAssets;
        }
    }

    if actor_norm_tie(cluster, index, view.actor_set.primary, primary_norm) {
        return AmbiguityReason::ActorNormTie;
    }

    AmbiguityReason::Other {
        context: "unclassified_topology",
    }
}

fn reentrant_hook_collision(cluster: &Cluster, index: &TransferIndex<'_>) -> bool {
    let prefix = &cluster.trace_path_prefix;
    for r in &cluster.transfer_refs {
        let Some(v) = index.get(*r) else {
            continue;
        };
        let path = TracePath(v.transfer.origin_trace.clone());
        if !prefix.is_prefix_of(&path) {
            return true;
        }
    }
    false
}

fn structural_gap(cluster: &Cluster, view: &ClusterView<'_>) -> bool {
    let frame_span_size = cluster.frame_span.1.saturating_sub(cluster.frame_span.0);
    if frame_span_size <= 1 {
        return false;
    }
    let expected = (frame_span_size / 10).max(1);
    view.transfer_count() < expected
}
