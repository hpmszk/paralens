//! Exchange: address A has ≥1 asset with net > 0 and ≥1 with net < 0; each asset is purely
//! inbound OR purely outbound (gross_in > 0 XOR gross_out > 0). Excludes round-trips and mixed flows.

use std::collections::HashSet;

use alloy_primitives::Address;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;

fn asset_pure_in_or_out(entry: &crate::engine::flow::FlowEntry) -> bool {
    let zero = alloy_primitives::U256::ZERO;
    let has_in = entry.gross_in > zero;
    let has_out = entry.gross_out > zero;
    has_in != has_out
}

/// For address A: S_pos = assets with net > 0, S_neg = assets with net < 0. Exchange requires
/// Count(Δ < 0) >= 1, Count(Δ > 0) >= 1, and at least two different assets. Each asset must be
/// purely inbound or purely outbound (gross_in > 0 XOR gross_out > 0). Only unclaimed transfers.
pub fn detect(
    ctx: &FlowState,
    transfers: &[Transfer],
    claimed: &HashSet<usize>,
) -> Vec<Primitive> {
    let mut out = Vec::new();
    let mut by_addr: std::collections::HashMap<
        Address,
        Vec<(AssetId, crate::engine::flow::FlowEntry)>,
    > = std::collections::HashMap::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net == alloy_primitives::I256::ZERO {
            continue;
        }
        if !asset_pure_in_or_out(entry) {
            continue;
        }
        by_addr
            .entry(*addr)
            .or_default()
            .push((*asset, entry.clone()));
    }
    let mut addrs: Vec<_> = by_addr.iter().collect();
    addrs.sort_by_key(|(addr, _)| addr.0);
    let mut local_claimed: HashSet<usize> = HashSet::new();
    for (addr, assets_entries) in addrs {
        let has_pos = assets_entries
            .iter()
            .any(|(_, e)| e.net > alloy_primitives::I256::ZERO);
        let has_neg = assets_entries
            .iter()
            .any(|(_, e)| e.net < alloy_primitives::I256::ZERO);
        if !has_pos || !has_neg {
            continue;
        }
        let assets: Vec<AssetId> = assets_entries.iter().map(|(a, _)| *a).collect();
        if assets.len() < 2 {
            continue;
        }
        let asset_set: HashSet<AssetId> = assets.iter().copied().collect();
        let transfer_refs: Vec<TransferRef> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| {
                !claimed.contains(ix)
                    && !local_claimed.contains(ix)
                    && (t.from == *addr || t.to == *addr)
                    && asset_set.contains(&t.asset)
            })
            .map(|(ix, _)| TransferRef(ix))
            .collect();
        if transfer_refs.is_empty() {
            continue;
        }
        for r in &transfer_refs {
            local_claimed.insert(r.0);
        }
        out.push(Primitive::new(
            PrimitiveKind::Exchange,
            vec![*addr],
            assets,
            transfer_refs,
        ));
    }
    out
}
