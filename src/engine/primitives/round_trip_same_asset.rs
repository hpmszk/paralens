//! RoundTripSameAsset: for (A, asset), net(A, asset) == 0 and gross_in > 0 and gross_out > 0.
//! Only claims transfers where *both* endpoints have net 0 for that asset (relay does not absorb
//! initiator one-sided outflow). No semantics; Layer 6 interprets (flash loan, etc).

use std::collections::HashSet;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

/// Emit only when none of the (A, asset) transfers have been claimed yet, so we claim the full set.
/// Only include a transfer if both t.from and t.to have net == 0 for this asset (so initiator→relay
/// and relay→non-relay are not claimed; they remain for SingleAssetOutflow/SingleAssetInflow).
/// At most one primitive per set of transfers: multiple (addr, asset) can share the same round-trip.
pub fn detect(
    ctx: &FlowState,
    transfers: &[Transfer],
    claimed: &HashSet<usize>,
) -> Vec<Primitive> {
    let zero_i = alloy_primitives::I256::ZERO;
    let zero_u = alloy_primitives::U256::ZERO;
    let mut out = Vec::new();
    let mut local_claimed: HashSet<usize> = HashSet::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net != zero_i {
            continue;
        }
        if entry.gross_in <= zero_u || entry.gross_out <= zero_u {
            continue;
        }
        let refs_for_aa: Vec<usize> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| {
                if t.from == t.to {
                    return false;
                }
                if (t.from != *addr && t.to != *addr) || t.asset != *asset {
                    return false;
                }
                if claimed.contains(ix) {
                    return false;
                }
                // Both endpoints must have net 0 for this asset (relay must not absorb initiator intent).
                let from_net_zero = ctx
                    .per_address_asset
                    .get(&(t.from, *asset))
                    .map(|e| e.net == zero_i)
                    .unwrap_or(false);
                let to_net_zero = ctx
                    .per_address_asset
                    .get(&(t.to, *asset))
                    .map(|e| e.net == zero_i)
                    .unwrap_or(false);
                from_net_zero && to_net_zero
            })
            .map(|(ix, _)| ix)
            .collect();
        if refs_for_aa.is_empty() {
            continue;
        }
        if refs_for_aa.iter().any(|ix| claimed.contains(ix) || local_claimed.contains(ix)) {
            continue;
        }
        for ix in &refs_for_aa {
            local_claimed.insert(*ix);
        }
        let transfer_refs: Vec<TransferRef> = refs_for_aa.into_iter().map(TransferRef).collect();
        out.push(Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![*addr],
            vec![*asset],
            transfer_refs,
        ));
    }
    out
}
