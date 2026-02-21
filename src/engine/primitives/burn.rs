//! Burn primitive: t.to == ZERO, t.from != ZERO, t.amount > 0. One primitive per transfer.

use std::collections::HashSet;

use alloy_primitives::Address;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

/// Detects burns: each transfer independently forms one Burn primitive. Ignores already-claimed.
pub fn detect(
    _ctx: &FlowState,
    transfers: &[Transfer],
    claimed: &HashSet<usize>,
) -> Vec<Primitive> {
    let zero = Address::ZERO;
    let mut out = Vec::new();
    for (ix, t) in transfers.iter().enumerate() {
        if claimed.contains(&ix) {
            continue;
        }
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
