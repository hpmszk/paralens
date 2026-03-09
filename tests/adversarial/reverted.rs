//! Reverted transaction: engine must return no movements/transfers/flow. Optional attempted reconstruction.

use crate::common::{erc20_log, raw_tx, tx_hash};
use paralens::engine::reconstruct_movements_attempted;
use paralens::run_with_primitives;

#[test]
fn reverted_tx_canonical_path_no_movements() {
    let from = super::helpers::addr(1);
    let to = super::helpers::addr(2);
    let token = super::helpers::addr(0xaa);
    let mut raw = raw_tx(tx_hash(1), from, Some(to), 0, vec![], vec![]);
    raw.status = 0;
    raw.logs = vec![erc20_log(token, from, to, 100, 0)];

    let (outcome, _, movements, transfers, flow, _) = run_with_primitives(raw.clone(), None);
    assert!(!outcome.is_success());
    assert!(
        movements.is_empty(),
        "reverted tx must produce no movements"
    );
    assert!(transfers.is_empty());
    assert!(flow.per_address_asset.is_empty());
}

#[test]
fn reverted_tx_attempted_reconstruction_optional() {
    let from = crate::adversarial::helpers::addr(1);
    let to = crate::adversarial::helpers::addr(2);
    let token = crate::adversarial::helpers::addr(0xaa);
    let mut raw = raw_tx(tx_hash(2), from, Some(to), 0, vec![], vec![]);
    raw.status = 0;
    raw.logs = vec![erc20_log(token, from, to, 100, 0)];

    let attempted = reconstruct_movements_attempted(&raw);
    let _ = attempted;
}
