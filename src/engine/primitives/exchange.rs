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

/// For address A: S_pos = assets with net > 0, S_neg = assets with net < 0. If |S_pos| >= 1,
/// |S_neg| >= 1, and for every asset in S_pos ∪ S_neg we have gross_in > 0 XOR gross_out > 0,
/// emit Exchange. Only includes unclaimed transfers.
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
    for (addr, assets_entries) in &by_addr {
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
        let asset_set: HashSet<AssetId> = assets.iter().copied().collect();
        let transfer_refs: Vec<TransferRef> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| {
                !claimed.contains(ix)
                    && (t.from == *addr || t.to == *addr)
                    && asset_set.contains(&t.asset)
            })
            .map(|(ix, _)| TransferRef(ix))
            .collect();
        if transfer_refs.is_empty() {
            continue;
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
