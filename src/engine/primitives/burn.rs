//! Burn primitive: transfer to ZERO with supply semantics.
//!
//! **Ideal rule:** Burn requires (A) transfer to ZERO **and** (B) token supply decrease.
//! Without chain state we cannot validate totalSupply before/after; we only require
//! t.to == ZERO, t.from != ZERO, t.amount > 0. A future supply-validation layer can
//! filter false burns when totalSupply_before/after is available.
//! Native base-fee burn is **not** a transfer (see gas_accounting); never classified here.

use std::collections::HashSet;

use alloy_primitives::Address;

use crate::engine::flow::FlowState;
use crate::engine::primitives::types::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::transfers::Transfer;

/// Detects burns: each transfer to ZERO (from != ZERO, amount > 0) forms one Burn. Ignores already-claimed.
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
