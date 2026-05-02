//! `MintAgainstAsset` (`docs/motifs.md` §6.3).

use std::collections::BTreeMap;

use alloy_primitives::Address;

use crate::execution_graph::cluster::ClusterId;
use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, L4TransferView, TopologicalMotif, TransferIndex};
use crate::reconstruction::AssetId;

const MAX_MINT_ANY_EDGE_HOPS: usize = 8;

/// Causal distance for mint: same-cluster emitter check, else bounded `FrameContains`, else
/// shortest path on the full causal graph (handoff + frame edges) for sibling mint clusters.
fn mint_causal_distance(
    counterparty: Address,
    mint: L4TransferView<'_>,
    adj: &CausalAdjacency,
    deposit_cluster: ClusterId,
) -> Option<u8> {
    if mint.cluster_id == deposit_cluster {
        return (mint.emitter_storage_owner() == counterparty).then_some(0);
    }
    if let Some(d) = adj.frame_contains_min_hops(deposit_cluster, mint.cluster_id, 3) {
        return Some(d);
    }
    let hops = adj.shortest_path_len_clusters(deposit_cluster, mint.cluster_id)?;
    if hops <= MAX_MINT_ANY_EDGE_HOPS {
        Some(hops.min(255) as u8)
    } else {
        None
    }
}

fn ancillary_same_asset_to_primary(
    t: L4TransferView<'_>,
    primary: Address,
    consume_asset: AssetId,
) -> bool {
    !t.mint_flag
        && !t.burn_flag
        && t.to_storage_owner() == primary
        && t.transfer.asset == consume_asset
}

/// Exactly one mint-to-primary with asset distinct from consumed asset; other `to_primary` rows
/// may only be same-asset non-mint inflows (router / wrap bookkeeping).
fn canonical_mint_in_to_primary_slice<'a>(
    to_primary: &'a [L4TransferView<'a>],
    primary: Address,
    consume_asset: AssetId,
) -> Option<L4TransferView<'a>> {
    let mints: Vec<L4TransferView<'_>> = to_primary
        .iter()
        .copied()
        .filter(|t| {
            t.mint_flag
                && !t.burn_flag
                && t.to_storage_owner() == primary
                && t.transfer.asset != consume_asset
        })
        .collect();
    if mints.len() != 1 {
        return None;
    }
    let mint = mints[0];
    for t in to_primary.iter().copied() {
        if t.ref_ == mint.ref_ {
            continue;
        }
        if ancillary_same_asset_to_primary(t, primary, consume_asset) {
            continue;
        }
        return None;
    }
    Some(mint)
}

fn primary_involvement_count(view: &ClusterView<'_>, primary: Address) -> (usize, usize) {
    (
        view.from_primary.len()
            + view
                .other
                .iter()
                .filter(|t| t.from_storage_owner() == primary)
                .count(),
        view.to_primary.len()
            + view
                .other
                .iter()
                .filter(|t| t.to_storage_owner() == primary)
                .count(),
    )
}

/// Deposit cluster: `to_primary` may be empty or only same-asset non-mint echoes to `primary`.
fn deposit_to_primary_clean_for_cross_mint(
    view: &ClusterView<'_>,
    primary: Address,
    consume_asset: AssetId,
) -> bool {
    view.to_primary
        .iter()
        .copied()
        .all(|t| ancillary_same_asset_to_primary(t, primary, consume_asset))
}

pub fn try_mint_against_asset(
    view: &ClusterView<'_>,
    views: &BTreeMap<ClusterId, ClusterView<'_>>,
    _index: &TransferIndex<'_>,
    adj: &CausalAdjacency,
) -> Option<TopologicalMotif> {
    if view.from_primary.len() != 1 {
        return None;
    }
    let consume = view.from_primary[0];
    if consume.mint_flag || consume.burn_flag {
        return None;
    }

    let primary = view.actor_set.primary;
    if consume.from_storage_owner() != primary {
        return None;
    }

    let counterparty = consume.to_storage_owner();
    if counterparty == Address::ZERO {
        return None;
    }

    // P6 deposit cluster: no other outflow from primary
    if view
        .other
        .iter()
        .any(|t| t.from_storage_owner() == primary)
    {
        return None;
    }

    let find_mint = || -> Option<(L4TransferView<'_>, u8)> {
        if let Some(mint) = canonical_mint_in_to_primary_slice(
            &view.to_primary,
            primary,
            consume.transfer.asset,
        ) {
            if let Some(d) = mint_causal_distance(counterparty, mint, adj, view.cluster_id) {
                let (out_p, _) = primary_involvement_count(view, primary);
                if out_p == 1 && view.other.is_empty() {
                    return Some((mint, d));
                }
            }
        }

        for (cid, v) in views {
            if *cid == view.cluster_id {
                continue;
            }
            let Some(mint) = canonical_mint_in_to_primary_slice(
                &v.to_primary,
                primary,
                consume.transfer.asset,
            ) else {
                continue;
            };
            let Some(d) = mint_causal_distance(counterparty, mint, adj, view.cluster_id) else {
                continue;
            };
            if d == 0 {
                continue;
            }

            if v.from_primary.iter().any(|t| t.from_storage_owner() == primary) {
                continue;
            }
            if v.other.iter().any(|t| {
                t.from_storage_owner() == primary
                    || (t.to_storage_owner() == primary && !(t.ref_ == mint.ref_))
            }) {
                continue;
            }
            if !deposit_to_primary_clean_for_cross_mint(view, primary, consume.transfer.asset) {
                continue;
            }
            return Some((mint, d));
        }
        None
    };

    let (mint, dist) = find_mint()?;

    debug_assert!(
        dist <= MAX_MINT_ANY_EDGE_HOPS as u8,
        "I4.8: mint causal distance within hop cap"
    );

    Some(TopologicalMotif::MintAgainstAsset {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        counterparty,
        asset_consumed: consume.transfer.asset,
        asset_minted: mint.transfer.asset,
        amount_consumed: consume.transfer.amount,
        amount_minted: mint.transfer.amount,
        mint_causal_distance: dist,
        transfer_refs: vec![consume.ref_, mint.ref_],
    })
}
