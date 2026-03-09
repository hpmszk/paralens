//! Fake exchange: Token A → Contract → Token A. Must be RoundTripSameAsset, not Exchange.

use super::helpers::{
    addr, assert_total_delta_equals_primitive_delta, flow_and_primitives, transfer, tx_hash,
};
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn fake_exchange_same_asset_roundtrip_not_exchange() {
    let a = addr(1);
    let contract = addr(10);
    let token = addr(0xaa);
    let h = tx_hash(1);

    let transfers = vec![
        transfer(0, a, contract, AssetId::Erc20(token), 100, &h),
        transfer(1, contract, a, AssetId::Erc20(token), 100, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    assert_total_delta_equals_primitive_delta(&flow, &transfers, &primitives);

    let exchange_count = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    let round_trip_count = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
        .count();
    assert_eq!(exchange_count, 0);
    assert!(round_trip_count >= 1);
}
