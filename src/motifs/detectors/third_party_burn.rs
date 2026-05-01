//! `ThirdPartyBurnRedemption` (`docs/motifs.md` §6.5).

use alloy_primitives::Address;

use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif};

pub fn try_third_party_burn_redemption(view: &ClusterView<'_>) -> Option<TopologicalMotif> {
    if view.to_primary.len() != 1 {
        return None;
    }
    let redeem = view.to_primary[0];
    if redeem.mint_flag || redeem.burn_flag {
        return None;
    }

    let primary = view.actor_set.primary;
    if redeem.to_storage_owner() != primary {
        return None;
    }

    let counterparty = redeem.from_storage_owner();
    if counterparty == Address::ZERO || counterparty == primary {
        return None;
    }

    let mut burn_leg: Option<(Address, crate::motifs::types::L4TransferView<'_>)> = None;

    for t in view.all_transfer_views() {
        if t.ref_ == redeem.ref_ {
            continue;
        }

        if t.burn_flag && t.to_storage_owner() == Address::ZERO {
            let victim = t.from_storage_owner();
            if victim == Address::ZERO || victim == primary {
                continue;
            }
            if burn_leg.replace((victim, t)).is_some() {
                return None;
            }
            continue;
        }

        if !t.mint_flag
            && !t.burn_flag
            && t.to_storage_owner() == counterparty
            && t.from_storage_owner() != primary
        {
            let victim = t.from_storage_owner();
            if victim == Address::ZERO {
                continue;
            }
            if burn_leg.replace((victim, t)).is_some() {
                return None;
            }
        }
    }

    let (victim, burn_t) = burn_leg?;
    if victim == primary || victim == Address::ZERO {
        return None;
    }
    if counterparty == victim {
        return None;
    }

    let burn_initiated_by_actor = view.actor_set.initiator == primary;

    Some(TopologicalMotif::ThirdPartyBurnRedemption {
        span: ClusterSpan::Single(view.cluster_id),
        actor_set: view.actor_set.clone(),
        victim,
        counterparty,
        asset_burned: burn_t.transfer.asset,
        asset_redeemed: redeem.transfer.asset,
        amount_burned: burn_t.transfer.amount,
        amount_redeemed: redeem.transfer.amount,
        burn_initiated_by_actor,
        transfer_refs: vec![burn_t.ref_, redeem.ref_],
    })
}
