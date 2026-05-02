//! Per-cluster projection (`docs/motifs.md` §7.2).

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, U256};
use smallvec::SmallVec;

use crate::execution_graph::cluster::Cluster;

use super::actor_set::build_actor_set;
use super::types::{ClusterView, TransferIndex};

pub fn build_cluster_view<'a>(
    cluster: &Cluster,
    index: &'a TransferIndex<'a>,
    root_eoa: Address,
) -> ClusterView<'a> {
    let actor_set = build_actor_set(cluster, index, root_eoa);
    let primary = actor_set.primary;
    let execution_hub = actor_set.execution_hub;

    let mut view = ClusterView {
        cluster_id: cluster.id,
        frame_span: cluster.frame_span,
        trace_path_prefix: cluster.trace_path_prefix.clone(),
        from_primary: SmallVec::new(),
        to_primary: SmallVec::new(),
        from_execution_hub: SmallVec::new(),
        to_execution_hub: SmallVec::new(),
        mints: SmallVec::new(),
        burns: SmallVec::new(),
        other: SmallVec::new(),
        counterparties: BTreeSet::new(),
        asset_in: BTreeMap::new(),
        asset_out: BTreeMap::new(),
        actor_set,
        participating_addresses: cluster.participating_addresses.clone(),
    };

    for r in &cluster.transfer_refs {
        let Some(t) = index.get(*r) else {
            debug_assert!(false, "missing transfer in index");
            continue;
        };

        if t.mint_flag {
            view.mints.push(t);
        }
        if t.burn_flag {
            view.burns.push(t);
        }

        let from = t.from_storage_owner();
        let to = t.to_storage_owner();

        if from == primary {
            view.from_primary.push(t);
            if to != Address::ZERO {
                view.counterparties.insert(to);
                *view.asset_out.entry(t.transfer.asset).or_insert(U256::ZERO) += t.transfer.amount;
            }
        } else if to == primary {
            view.to_primary.push(t);
            if from != Address::ZERO {
                view.counterparties.insert(from);
                *view.asset_in.entry(t.transfer.asset).or_insert(U256::ZERO) += t.transfer.amount;
            }
        } else {
            view.other.push(t);
        }

        if execution_hub != primary {
            if from == execution_hub {
                view.from_execution_hub.push(t);
            } else if to == execution_hub {
                view.to_execution_hub.push(t);
            }
        }
    }

    view
}
