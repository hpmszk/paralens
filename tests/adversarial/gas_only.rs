//! Gas-only transaction: no value transfers, only gas used. Primitive output must be empty.

use crate::common::{raw_tx, tx_hash};
use paralens::run_with_primitives;

#[test]
fn gas_only_transaction_empty_primitives() {
    let from = super::helpers::addr(1);
    let raw = raw_tx(tx_hash(0), from, None, 0, vec![], vec![]);
    let (_, _, _, transfers, _, primitives) = run_with_primitives(raw, None);
    assert!(transfers.is_empty(), "no transfers");
    assert!(primitives.is_empty(), "primitive output must be empty");
}
