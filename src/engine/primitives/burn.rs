//! Burn primitive: asset flow from non-zero address to zero.

use crate::engine::flow::FlowState;
use crate::engine::transfers::Transfer;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};

use alloy_primitives::Address;

/// Detects burns: transfers where to == ZERO.
pub fn detect(_ctx: &FlowState, transfers: &[Transfer]) -> Vec<Primitive> {
    let zero = Address::ZERO;
    let mut out = Vec::new();
    for (ix, t) in transfers.iter().enumerate() {
        dbg!(t.from,t.to,t.amount);
        if t.to == zero && t.from != zero && t.amount > alloy_primitives::U256::ZERO {
            out.push(Primitive::new(
                PrimitiveKind::Burn,
                vec![t.from, zero],
                vec![t.asset],
                vec![TransferRef(ix)],
            ));
        }
    }
    out
}
