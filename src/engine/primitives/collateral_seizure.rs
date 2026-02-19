//! CollateralSeizure primitive: one address loses an asset (net negative) with no matching inflow for that address; another may gain.

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

/// Detects collateral seizure: (address, asset) with net negative (one-sided loss).
pub fn detect(ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let mut out = Vec::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net >= alloy_primitives::I256::ZERO {
            continue;
        }
        let mut refs = Vec::new();
        for (ix, t) in transfers.iter().enumerate() {
            if (t.from == *addr || t.to == *addr) && t.asset == *asset {
                refs.push(TransferRef(ix));
            }
        }
        if refs.is_empty() {
            continue;
        }
        out.push(Primitive::new(
            PrimitiveKind::CollateralSeizure,
            vec![*addr],
            vec![*asset],
            refs,
        ));
    }
    out
}
