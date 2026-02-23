//! SingleAssetOutflow: address A has net < 0 in exactly one asset and gross_out > 0 for that asset.
//! Transfers: all t where t.from == A for that asset (outflow leg only; refunds may exist).
//! Run after MultiAssetOutflow so multi-asset case is claimed first.

use std::collections::HashSet;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

/// For (A, asset): net(A, asset) < 0 and gross_out(A, asset) > 0. Emit only when A has exactly
/// one asset with that property (otherwise MultiAssetOutflow would have claimed). Only unclaimed transfers.
/// Allows refunds (gross_in > 0) so e.g. WETH swap with partial ETH refund still yields initiator outflow.
pub fn detect(
    ctx: &FlowState,
    transfers: &[Transfer],
    claimed: &HashSet<usize>,
) -> Vec<Primitive> {
    let zero_u = alloy_primitives::U256::ZERO;
    let mut by_addr: std::collections::HashMap<
        alloy_primitives::Address,
        Vec<crate::engine::reconstruction::AssetId>,
    > = std::collections::HashMap::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net >= alloy_primitives::I256::ZERO {
            continue;
        }
        if entry.gross_out == zero_u {
            continue;
        }
        by_addr.entry(*addr).or_default().push(*asset);
    }
    let mut out = Vec::new();
    for (addr, assets) in by_addr {
        if assets.len() != 1 {
            continue;
        }
        let asset = assets[0];
        let transfer_refs: Vec<TransferRef> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| {
                !claimed.contains(ix) && t.from != t.to && t.from == addr && t.asset == asset
            })
            .map(|(ix, _)| TransferRef(ix))
            .collect();
        if transfer_refs.is_empty() {
            continue;
        }
        out.push(Primitive::new(
            PrimitiveKind::SingleAssetOutflow,
            vec![addr],
            vec![asset],
            transfer_refs,
        ));
    }
    out
}
