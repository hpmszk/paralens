//! Exchange primitive: two (or more) assets with balanced flows at same address (e.g. swap).

use std::collections::{HashMap, HashSet};

use alloy_primitives::Address;

use crate::engine::flow::FlowState;
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

/// Detects exchange: same address has outflow of one asset and inflow of another (net non-zero in 2+ assets).
pub fn detect(ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let mut out = Vec::new();
    let per = &ctx.per_address_asset;
    let mut by_addr: HashMap<Address, Vec<(AssetId, crate::engine::flow::FlowEntry)>> = HashMap::new();
    for ((addr, asset), entry) in per {
        if entry.net != alloy_primitives::I256::ZERO {
            by_addr.entry(*addr).or_default().push((*asset, entry.clone()));
        }
    }
    for (addr, assets_entries) in &by_addr {
        if assets_entries.len() < 2 {
            continue;
        }
        let has_out = assets_entries.iter().any(|(_, e)| e.net < alloy_primitives::I256::ZERO);
        let has_in = assets_entries.iter().any(|(_, e)| e.net > alloy_primitives::I256::ZERO);
        if !has_out || !has_in {
            continue;
        }
        let assets: Vec<AssetId> = assets_entries.iter().map(|(a, _)| *a).collect();
        let mut indices = HashSet::new();
        for (ix, t) in transfers.iter().enumerate() {
            if (t.from == *addr || t.to == *addr) && assets.contains(&t.asset) {
                indices.insert(ix);
            }
        }
        let transfer_refs: Vec<TransferRef> = indices.into_iter().map(TransferRef).collect();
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
