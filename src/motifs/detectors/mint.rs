//! `MintAgainstAsset` (`docs/motifs.md` §6.3).

use std::collections::BTreeMap;

use alloy_primitives::Address;

use crate::execution_graph::cluster::ClusterId;
use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, L4TransferView, TopologicalMotif, TransferIndex};

fn causal_link_ok(
    counterparty: Address,
    mint: L4TransferView<'_>,
    adj: &CausalAdjacency,
    deposit_cluster: ClusterId,
) -> Option<u8> {
    if mint.cluster_id == deposit_cluster {
        return (mint.emitter_storage_owner() == counterparty).then_some(0);
    }
    adj.frame_contains_min_hops(deposit_cluster, mint.cluster_id, 3)
}

fn primary_involvement_count(view: &ClusterView<'_>, primary: Address) -> (usize, usize) {
    (
        view.from_primary.len() + view.other.iter().filter(|t| t.from_storage_owner() == primary).count(),
        view.to_primary.len() + view.other.iter().filter(|t| t.to_storage_owner() == primary).count(),
    )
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
        // Same-cluster candidate
        if view.to_primary.len() == 1 {
            let mint = view.to_primary[0];
            if mint.mint_flag
                && !mint.burn_flag
                && mint.to_storage_owner() == primary
                && mint.transfer.asset != consume.transfer.asset
            {
                if let Some(d) = causal_link_ok(counterparty, mint, adj, view.cluster_id) {
                    let (out_p, in_p) = primary_involvement_count(view, primary);
                    if out_p == 1 && in_p == 1 && view.other.is_empty() {
                        return Some((mint, d));
                    }
                }
            }
        }

        // Descendant clusters (factory / delegated minter)
        for (cid, v) in views {
            if *cid == view.cluster_id {
                continue;
            }
            let Some(hops) = adj.frame_contains_min_hops(view.cluster_id, *cid, 3) else {
                continue;
            };
            if hops == 0 {
                continue;
            }

            for pref in &v.to_primary {
                let mint = *pref;
                if !mint.mint_flag || mint.burn_flag {
                    continue;
                }
                if mint.to_storage_owner() != primary {
                    continue;
                }
                if mint.transfer.asset == consume.transfer.asset {
                    continue;
                }
                let Some(d) = causal_link_ok(counterparty, mint, adj, view.cluster_id) else {
                    continue;
                };
                // Mint cluster: only this inflow to primary, no outflow from primary
                if v.from_primary.iter().any(|t| t.from_storage_owner() == primary) {
                    continue;
                }
                if v.to_primary.len() != 1 {
                    continue;
                }
                if v.other.iter().any(|t| {
                    t.from_storage_owner() == primary
                        || (t.to_storage_owner() == primary && !(t.ref_ == mint.ref_))
                }) {
                    continue;
                }
                // Deposit cluster: no inflow to primary besides cross-cluster mint handled here — deposit view should not have to_primary for this pattern
                if !view.to_primary.is_empty() {
                    continue;
                }
                return Some((mint, d));
            }
        }
        None
    };

    let (mint, dist) = find_mint()?;

    debug_assert!(
        dist <= 3,
        "I4.8: mint causal distance must be <= 3 FrameContains hops"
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
