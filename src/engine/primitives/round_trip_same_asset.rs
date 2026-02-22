//! RoundTripSameAsset: for (A, asset), net(A, asset) == 0 and gross_in > 0 and gross_out > 0.
//! Transfers included: all for that (A, asset). No semantics; Layer 5 interprets (flash loan, repay, etc).

use std::collections::HashSet;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

/// Emit only when none of the (A, asset) transfers have been claimed yet, so we claim the full set.
/// At most one primitive per set of transfers: multiple (addr, asset) can share the same round-trip
/// (e.g. A↔B gives both A and B net 0); we must not emit duplicate primitives for the same refs.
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
            .filter(|(_, t)| (t.from == *addr || t.to == *addr) && t.asset == *asset)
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
