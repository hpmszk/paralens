//! Repayment primitive: same as TemporaryBorrow but with clear direction (e.g. user -> pool then pool -> user).
//! For now we treat as same pattern; can split by transfer order later.

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

/// Detects repayment: same (address, asset) net zero with both in and out (subset of TemporaryBorrow).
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
            PrimitiveKind::Repayment,
            vec![*addr],
            vec![*asset],
            refs,
        ));
    }
    out
}
