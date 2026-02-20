//! Mint primitive: asset flow from zero address to non-zero.

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

use alloy_primitives::Address;

/// Detects mints: transfers where from == ZERO (or flow shows ZERO as source).
pub fn detect(_ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let zero = Address::ZERO;
    let mut out = Vec::new();
    for (ix, t) in transfers.iter().enumerate() {
        dbg!(t.from,t.to,t.amount);
        if t.from == zero && t.to != zero && t.amount > alloy_primitives::U256::ZERO {
            out.push(Primitive::new(
                PrimitiveKind::Mint,
                vec![zero, t.to],
                vec![t.asset],
                vec![TransferRef(ix)],
            ));
        }
    }
    out
}
