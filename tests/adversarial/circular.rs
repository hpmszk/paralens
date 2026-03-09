//! Circular routing: A → B → C → A. Net zero; should be RoundTripSameAsset or Unclassified.

use super::helpers::{
    addr, assert_total_delta_equals_primitive_delta, flow_and_primitives, transfer, tx_hash,
};
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn circular_routing_a_b_c_a_net_zero() {
    let a = addr(1);
    let b = addr(2);
    let c = addr(3);
    let token = addr(0xaa);
    let h = tx_hash(1);

    let transfers = vec![
        transfer(0, a, b, AssetId::Erc20(token), 100, &h),
        transfer(1, b, c, AssetId::Erc20(token), 100, &h),
        transfer(2, c, a, AssetId::Erc20(token), 100, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    assert_total_delta_equals_primitive_delta(&flow, &transfers, &primitives);

    let net_a = flow
        .per_address_asset
        .get(&(a, AssetId::Erc20(token)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    let net_b = flow
        .per_address_asset
        .get(&(b, AssetId::Erc20(token)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    let net_c = flow
        .per_address_asset
        .get(&(c, AssetId::Erc20(token)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    assert_eq!(net_a, alloy_primitives::I256::ZERO);
    assert_eq!(net_b, alloy_primitives::I256::ZERO);
    assert_eq!(net_c, alloy_primitives::I256::ZERO);

    let round_trip = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::RoundTripSameAsset);
    let unclassified = primitives
        .iter()
        .any(|p| p.kind == paralens::PrimitiveKind::Unclassified);
    assert!(round_trip || unclassified);
}
