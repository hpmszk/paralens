//! RoundTripSameAsset: for (A, asset), net(A, asset) ≈ 0 and gross_in > 0 and gross_out > 0.
//! Uses a tolerance so flash loans with fees (e.g. Aave 0.09%) still produce RoundTrip.
//! Only claims transfers where *both* endpoints have net ≈ 0 for that asset (relay does not absorb
//! initiator one-sided outflow). No semantics; Layer 6 interprets (flash loan, etc).

use std::collections::HashSet;

use alloy_primitives::U256;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

/// Tolerance in basis points (1 bps = 0.01%). 100 bps = 1.0% captures higher-fee flash loans.
const ROUND_TRIP_TOLERANCE_BPS: u64 = 100;

/// True if net is "near zero" relative to gross (for flash loan fee tolerance).
fn net_near_zero(entry: &crate::engine::flow::FlowEntry) -> bool {
    let net_abs = entry.net.unsigned_abs();
    let gross_max = entry.gross_in.max(entry.gross_out);
    if gross_max == U256::ZERO {
        return true;
    }
    net_abs * U256::from(10_000u64) <= gross_max * U256::from(ROUND_TRIP_TOLERANCE_BPS)
}

/// Emit only when none of the (A, asset) transfers have been claimed yet, so we claim the full set.
/// Only include a transfer if both t.from and t.to have net ≈ 0 for this asset (so initiator→relay
/// and relay→non-relay are not claimed; they remain for SingleAssetOutflow/SingleAssetInflow).
/// At most one primitive per set of transfers: multiple (addr, asset) can share the same round-trip.
pub fn detect(ctx: &FlowState, transfers: &[Transfer], claimed: &HashSet<usize>) -> Vec<Primitive> {
    let zero_u = alloy_primitives::U256::ZERO;
    let mut out = Vec::new();
    let mut local_claimed: HashSet<usize> = HashSet::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if !net_near_zero(entry) {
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
                // Both endpoints must have net ≈ 0 for this asset (relay must not absorb initiator intent).
                let from_net_near_zero = ctx
                    .per_address_asset
                    .get(&(t.from, *asset))
                    .map(net_near_zero)
                    .unwrap_or(false);
                let to_net_near_zero = ctx
                    .per_address_asset
                    .get(&(t.to, *asset))
                    .map(net_near_zero)
                    .unwrap_or(false);
                from_net_near_zero && to_net_near_zero
            })
            .map(|(ix, _)| ix)
            .collect();
        if refs_for_aa.is_empty() {
            continue;
        }
        if refs_for_aa
            .iter()
            .any(|ix| claimed.contains(ix) || local_claimed.contains(ix))
        {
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
