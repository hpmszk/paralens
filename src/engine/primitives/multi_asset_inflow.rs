//! MultiAssetInflow: address A has net > 0 in ≥2 assets and gross_out == 0 for each.
//! Transfers included: all t where t.to == A for assets in S. Pure structural; no exchange overlap.

use std::collections::HashSet;

use alloy_primitives::Address;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;

/// For address A: S = { assets | net(A, asset) > 0 }. If |S| >= 2 and for all assets in S
/// gross_out(A, asset) == 0, emit MultiAssetInflow. Only includes unclaimed transfers.
pub fn detect(
    ctx: &FlowState,
    transfers: &[Transfer],
    claimed: &HashSet<usize>,
) -> Vec<Primitive> {
    let zero_u = alloy_primitives::U256::ZERO;
    let mut out = Vec::new();
    let mut by_addr: std::collections::HashMap<Address, Vec<AssetId>> = std::collections::HashMap::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net <= alloy_primitives::I256::ZERO {
            continue;
        }
        if entry.gross_out != zero_u {
            continue;
        }
        by_addr.entry(*addr).or_default().push(*asset);
    }
    for (addr, assets) in &by_addr {
        if assets.len() < 2 {
            continue;
        }
        let asset_set: HashSet<AssetId> = assets.iter().copied().collect();
        let transfer_refs: Vec<TransferRef> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| !claimed.contains(ix) && t.to == *addr && asset_set.contains(&t.asset))
            .map(|(ix, _)| TransferRef(ix))
            .collect();
        if transfer_refs.is_empty() {
            continue;
        }
        out.push(Primitive::new(
            PrimitiveKind::MultiAssetInflow,
            vec![*addr],
            assets.clone(),
            transfer_refs,
        ));
    }
    out
}
