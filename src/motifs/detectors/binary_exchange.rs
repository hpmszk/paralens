//! `BinaryExchange` (`docs/motifs.md` §6.1).

use alloy_primitives::Address;

use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif};

pub fn try_binary_exchange(view: &ClusterView<'_>) -> Option<TopologicalMotif> {
    let (from_a, to_a, _) = view.exchange_focal_transfers();
    if from_a.len() != 1 || to_a.len() != 1 {
        return None;
    }

    let out = from_a[0];
    let in_ = to_a[0];

    if out.mint_flag || out.burn_flag || in_.mint_flag || in_.burn_flag {
        return None;
    }

    let counterparty_out = out.to_storage_owner();
    let counterparty_in = in_.from_storage_owner();
    if counterparty_out != counterparty_in {
        return None;
    }
    if counterparty_out == Address::ZERO {
        return None;
    }
    if out.transfer.asset == in_.transfer.asset {
        return None;
    }

    debug_assert_ne!(
        in_.transfer.asset,
        out.transfer.asset,
        "I4.5: BinaryExchange distinct assets"
    );

    Some(TopologicalMotif::BinaryExchange {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        counterparty: counterparty_out,
        asset_in: in_.transfer.asset,
        asset_out: out.transfer.asset,
        amount_in: in_.transfer.amount,
        amount_out: out.transfer.amount,
        transfer_refs: vec![out.ref_, in_.ref_],
    })
}
