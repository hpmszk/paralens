use std::collections::BTreeSet;

use alloy_primitives::Address;

use crate::execution_graph::causal::{CausalEdge, EdgeKind};
use crate::execution_graph::cluster::{Cluster, ClusterId};
use crate::reconstruction::{AssetId, Transfer};

pub fn build_asset_handoff_edges(clusters: &[Cluster], transfers: &[Transfer]) -> Vec<CausalEdge> {
    let mut producers: BTreeSet<(AssetId, Address, ClusterId, usize)> = BTreeSet::new();
    let mut consumers: BTreeSet<(AssetId, Address, ClusterId, usize)> = BTreeSet::new();

    for cluster in clusters {
        for transfer_ref in &cluster.transfer_refs {
            let transfer = &transfers[transfer_ref.0];
            producers.insert((transfer.asset, transfer.to, cluster.id, cluster.frame_span.0));
            consumers.insert((transfer.asset, transfer.from, cluster.id, cluster.frame_span.0));
        }
    }

    let mut emitted: BTreeSet<(ClusterId, ClusterId, AssetId, Address)> = BTreeSet::new();
    for (asset_p, via_p, from_id, from_start) in &producers {
        for (asset_c, via_c, to_id, to_start) in &consumers {
            if asset_p != asset_c || via_p != via_c {
                continue;
            }
            if from_id == to_id {
                continue;
            }
            if to_start <= from_start {
                continue;
            }
            emitted.insert((*from_id, *to_id, *asset_p, *via_p));
        }
    }

    emitted
        .into_iter()
        .map(|(from, to, asset, via)| CausalEdge {
            from,
            to,
            kind: EdgeKind::AssetHandoff { asset, via },
        })
        .collect()
}
