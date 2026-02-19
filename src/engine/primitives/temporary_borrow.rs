//! TemporaryBorrow primitive: same asset, same address, inflow then outflow (or vice versa) with matching amount.

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

/// Detects temporary borrow: for an (address, asset) with net zero but non-zero gross_in and gross_out.
pub fn detect(ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let mut out = Vec::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net != alloy_primitives::I256::ZERO {
            continue;
        }
        if entry.gross_in == alloy_primitives::U256::ZERO || entry.gross_out == alloy_primitives::U256::ZERO {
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
            PrimitiveKind::TemporaryBorrow,
            vec![*addr],
            vec![*asset],
            refs,
        ));
    }
    out
}
