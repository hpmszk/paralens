//! MultiAssetOutflow: address A has net < 0 across more than one asset and gross_out > 0
//! for each of those assets.

use std::collections::HashSet;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

pub fn detect(ctx: &FlowState, transfers: &[Transfer], claimed: &HashSet<usize>) -> Vec<Primitive> {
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
        if assets.len() <= 1 {
            continue;
        }
        let transfer_refs: Vec<TransferRef> = transfers
            .iter()
            .enumerate()
            .filter(|(ix, t)| {
                !claimed.contains(ix)
                    && t.from != t.to
                    && t.from == addr
                    && assets.contains(&t.asset)
            })
            .map(|(ix, _)| TransferRef(ix))
            .collect();
        if transfer_refs.is_empty() {
            continue;
        }
        out.push(Primitive::new(
            PrimitiveKind::MultiAssetOutflow,
            vec![addr],
            assets,
            transfer_refs,
        ));
    }
    out
}
