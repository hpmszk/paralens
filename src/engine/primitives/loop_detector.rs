//! Loop primitive: same address (and optionally same asset) net zero over a set of transfers (round-trip).

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

/// Detects loop: (address, asset) with net zero and non-zero gross (already covered by TemporaryBorrow/Repayment).
/// Emit as Loop when we want to label round-trips distinctly; for now we treat net-zero same-address same-asset as loop.
pub fn detect(ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let mut out = Vec::new();
    for ((addr, asset), entry) in &ctx.per_address_asset {
        if entry.net != alloy_primitives::I256::ZERO {
            continue;
        }
        if entry.gross_in == alloy_primitives::U256::ZERO && entry.gross_out == alloy_primitives::U256::ZERO {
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
            PrimitiveKind::Loop,
            vec![*addr],
            vec![*asset],
            refs,
        ));
    }
    out
}
