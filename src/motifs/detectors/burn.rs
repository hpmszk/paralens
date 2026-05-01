//! `BurnForAsset` (`docs/motifs.md` §6.4).

use std::collections::BTreeMap;

use alloy_primitives::Address;

use crate::execution_graph::cluster::ClusterId;
use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, L4TransferView, TopologicalMotif, TransferIndex};

fn causal_link_ok_burn(
    counterparty: Address,
    burn: L4TransferView<'_>,
    adj: &CausalAdjacency,
    burn_cluster: ClusterId,
) -> Option<u8> {
    if burn.cluster_id == burn_cluster {
        return (burn.emitter_storage_owner() == counterparty).then_some(0);
    }
    adj.frame_contains_min_hops(burn_cluster, burn.cluster_id, 3)
}

pub fn try_burn_for_asset(
    view: &ClusterView<'_>,
    views: &BTreeMap<ClusterId, ClusterView<'_>>,
    _index: &TransferIndex<'_>,
    adj: &CausalAdjacency,
) -> Option<TopologicalMotif> {
    let primary = view.actor_set.primary;

    let find_burn_receive = || -> Option<(L4TransferView<'_>, L4TransferView<'_>, u8)> {
        // Same-cluster: one burn from primary, one inflow from counterparty
        if view.from_primary.len() == 1 && view.to_primary.len() == 1 {
            let burn = view.from_primary[0];
            let recv = view.to_primary[0];
            if burn.burn_flag
                && burn.from_storage_owner() == primary
                && !burn.mint_flag
                && !recv.mint_flag
                && !recv.burn_flag
                && recv.to_storage_owner() == primary
                && burn.transfer.asset != recv.transfer.asset
            {
                let counterparty = recv.from_storage_owner();
                if counterparty != Address::ZERO {
                    if let Some(d) = causal_link_ok_burn(counterparty, burn, adj, view.cluster_id)
                    {
                        if view.other.is_empty() {
                            return Some((burn, recv, d));
                        }
                    }
                }
            }
        }

        // Burn in descendant, receive in this cluster (or vice versa) — search
        for (cid, v) in views {
            if *cid == view.cluster_id {
                continue;
            }

            // Receive leg in `view`, burn in descendant
            if let Some(hops) = adj.frame_contains_min_hops(view.cluster_id, *cid, 3) {
                if hops > 0
                    && view.to_primary.len() == 1
                    && view.from_primary.is_empty()
                    && view.other.iter().all(|t| t.to_storage_owner() != primary)
                {
                    let recv = view.to_primary[0];
                    if recv.mint_flag || recv.burn_flag || recv.to_storage_owner() != primary {
                        continue;
                    }
                    let counterparty = recv.from_storage_owner();
                    if counterparty == Address::ZERO {
                        continue;
                    }
                    if v.from_primary.len() == 1 && v.to_primary.is_empty() {
                        let burn = v.from_primary[0];
                        if !burn.burn_flag || burn.from_storage_owner() != primary {
                            continue;
                        }
                        if burn.transfer.asset == recv.transfer.asset {
                            continue;
                        }
                        if let Some(d) = causal_link_ok_burn(counterparty, burn, adj, *cid) {
                            if v.other.iter().all(|t| t.from_storage_owner() != primary) {
                                return Some((burn, recv, d));
                            }
                        }
                    }
                }
            }
        }
        None
    };

    let (burn, recv, dist) = find_burn_receive()?;

    debug_assert!(dist <= 3, "I4.8: burn causal distance bound");

    Some(TopologicalMotif::BurnForAsset {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        counterparty: recv.from_storage_owner(),
        asset_burned: burn.transfer.asset,
        asset_received: recv.transfer.asset,
        amount_burned: burn.transfer.amount,
        amount_received: recv.transfer.amount,
        burn_causal_distance: dist,
        transfer_refs: vec![burn.ref_, recv.ref_],
    })
}
