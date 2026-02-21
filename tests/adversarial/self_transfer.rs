//! Self-transfer spam: user sends token to self through multiple hops.

use super::helpers::{
    assert_total_delta_equals_primitive_delta, flow_and_primitives, transfer, addr, tx_hash,
};
use paralens::engine::AssetId;

#[test]
fn self_transfer_spam_multiple_hops_collapses_invariant_holds() {
    let a = addr(1);
    let c1 = addr(10);
    let c2 = addr(11);
    let token = addr(0xaa);
    let h = tx_hash(1);
    let transfers = vec![
        transfer(0, a, c1, AssetId::Erc20(token), 100, &h),
        transfer(1, c1, c2, AssetId::Erc20(token), 100, &h),
        transfer(2, c2, a, AssetId::Erc20(token), 100, &h),
    ];
    let (flow, primitives) = flow_and_primitives(&transfers);
    assert_total_delta_equals_primitive_delta(&flow, &transfers, &primitives);
}

#[test]
fn self_transfer_direct_self_net_zero() {
    let a = addr(1);
    let token = addr(0xaa);
    let h = tx_hash(2);
    let transfers = vec![transfer(0, a, a, AssetId::Erc20(token), 50, &h)];
    let (flow, primitives) = flow_and_primitives(&transfers);
    assert_total_delta_equals_primitive_delta(&flow, &transfers, &primitives);
}
