//! `LinearTransfer` (`docs/motifs.md` §6.7).

use alloy_primitives::Address;

use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif};

pub fn try_linear_transfer(view: &ClusterView<'_>) -> Option<TopologicalMotif> {
    if view.transfer_count() != 1 {
        return None;
    }

    let t = view
        .from_primary
        .first()
        .copied()
        .or_else(|| view.to_primary.first().copied())
        .or_else(|| view.other.first().copied())?;

    if t.mint_flag || t.burn_flag {
        return None;
    }
    if t.from_storage_owner() == Address::ZERO || t.to_storage_owner() == Address::ZERO {
        return None;
    }

    Some(TopologicalMotif::LinearTransfer {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        from: t.from_storage_owner(),
        to: t.to_storage_owner(),
        asset: t.transfer.asset,
        amount: t.transfer.amount,
        transfer_refs: vec![t.ref_],
    })
}
