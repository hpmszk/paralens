//! `MultiAssetExchange` (`docs/motifs.md` §6.2).

use std::collections::BTreeSet;

use alloy_primitives::Address;
use alloy_primitives::U256;

use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, L4TransferView, TopologicalMotif};

pub fn try_multi_asset_exchange(view: &ClusterView<'_>) -> Option<TopologicalMotif> {
    let (from_a, to_a, focal) = view.exchange_focal_transfers();

    let mut counterparty: Option<Address> = None;
    for t in from_a.iter().chain(to_a.iter()) {
        if t.mint_flag || t.burn_flag {
            return None;
        }
        let cp = if t.from_storage_owner() == focal {
            t.to_storage_owner()
        } else if t.to_storage_owner() == focal {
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

    let mut inflows_map = std::collections::BTreeMap::new();
    let mut outflows_map = std::collections::BTreeMap::new();
    for t in to_a.iter() {
        if t.mint_flag || t.burn_flag {
            return None;
        }
        let cp = t.from_storage_owner();
        if cp != Address::ZERO && t.to_storage_owner() == focal {
            *inflows_map.entry(t.transfer.asset).or_insert(U256::ZERO) += t.transfer.amount;
        }
    }
    for t in from_a.iter() {
        if t.mint_flag || t.burn_flag {
            return None;
        }
        let cp = t.to_storage_owner();
        if cp != Address::ZERO && t.from_storage_owner() == focal {
            *outflows_map.entry(t.transfer.asset).or_insert(U256::ZERO) += t.transfer.amount;
        }
    }

    let mut inflows: Vec<_> = inflows_map.iter().map(|(a, u)| (*a, *u)).collect();
    let mut outflows: Vec<_> = outflows_map.iter().map(|(a, u)| (*a, *u)).collect();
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

    let mut transfer_refs: Vec<_> = from_a
        .iter()
        .chain(to_a.iter())
        .map(|t: &L4TransferView<'_>| t.ref_)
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
