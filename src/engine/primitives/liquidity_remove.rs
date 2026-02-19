//! LiquidityRemove primitive: multiple assets flowing out from the same address.

use std::collections::{HashMap, HashSet};

use crate::engine::flow::FlowState;
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

/// Detects liquidity remove: one address has net negative (outflow) in 2+ distinct assets.
pub fn detect(ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let mut out = Vec::new();
    let mut by_addr: HashMap<alloy_primitives::Address, Vec<(AssetId, crate::engine::flow::FlowEntry)>> = HashMap::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net < alloy_primitives::I256::ZERO {
            by_addr.entry(*addr).or_default().push((*asset, entry.clone()));
        }
    }
    for (addr, assets_entries) in &by_addr {
        if assets_entries.len() < 2 {
            continue;
        }
        let assets: Vec<AssetId> = assets_entries.iter().map(|(a, _)| *a).collect();
        let mut indices = HashSet::new();
        for (ix, t) in transfers.iter().enumerate() {
            if t.from == *addr && assets.contains(&t.asset) {
                indices.insert(ix);
            }
        }
        let transfer_refs: Vec<TransferRef> = indices.into_iter().map(TransferRef).collect();
        if transfer_refs.is_empty() {
            continue;
        }
        out.push(Primitive::new(
            PrimitiveKind::LiquidityRemove,
            vec![*addr],
            assets,
            transfer_refs,
        ));
    }
    out
}
