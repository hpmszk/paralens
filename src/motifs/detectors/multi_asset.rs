//! `MultiAssetExchange` (`docs/motifs.md` §6.2).

use std::collections::BTreeSet;

use alloy_primitives::Address;

use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif};

pub fn try_multi_asset_exchange(view: &ClusterView<'_>) -> Option<TopologicalMotif> {
    let primary = view.actor_set.primary;

    let mut counterparty: Option<Address> = None;
    for t in view.from_primary.iter().chain(view.to_primary.iter()) {
        if t.mint_flag || t.burn_flag {
            return None;
        }
        let cp = if t.from_storage_owner() == primary {
            t.to_storage_owner()
        } else if t.to_storage_owner() == primary {
            t.from_storage_owner()
        } else {
            continue;
        };
        if cp == Address::ZERO {
            return None;
        }
        match counterparty {
            None => counterparty = Some(cp),
            Some(p) if p != cp => return None,
            _ => {}
        }
    }

    let counterparty = counterparty?;

    let mut inflows: Vec<_> = view.asset_in.iter().map(|(a, u)| (*a, *u)).collect();
    let mut outflows: Vec<_> = view.asset_out.iter().map(|(a, u)| (*a, *u)).collect();
    inflows.sort_by(|a, b| a.0.cmp(&b.0));
    outflows.sort_by(|a, b| a.0.cmp(&b.0));

    let in_set: BTreeSet<_> = inflows.iter().map(|(a, _)| *a).collect();
    let out_set: BTreeSet<_> = outflows.iter().map(|(a, _)| *a).collect();
    if !in_set.is_disjoint(&out_set) {
        return None;
    }

    if inflows.len() + outflows.len() < 3 {
        return None;
    }

    let mut transfer_refs: Vec<_> = view
        .from_primary
        .iter()
        .chain(view.to_primary.iter())
        .map(|t| t.ref_)
        .collect();
    transfer_refs.sort();

    Some(TopologicalMotif::MultiAssetExchange {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        counterparty,
        inflows,
        outflows,
        transfer_refs,
    })
}
