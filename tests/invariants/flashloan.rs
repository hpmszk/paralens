//! Flashloan invariant: RoundTripSameAsset — borrow then repay same asset in same tx; net_delta(asset) == 0.

use super::{
    assert_primitive_deltas_match_flow, flow_and_primitives, net_delta, transfer, addr,
    default_tx_hash,
};
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn flashloan_round_trip_same_asset_net_zero() {
    let a = addr(1);
    let pool = addr(10);
    let token = addr(0xaa);
    let h = default_tx_hash();

    // Borrow: pool -> user; Repay: user -> pool (same amount)
    let transfers = vec![
        transfer(0, pool, a, AssetId::Erc20(token), 1_000_000, &h),
        transfer(1, a, pool, AssetId::Erc20(token), 1_000_000, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let round_trips: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
        .collect();
    assert!(
        !round_trips.is_empty(),
        "flashloan (borrow+repay same asset) must be classified as RoundTripSameAsset"
    );
    assert!(
        round_trips.iter().any(|p| p.transfer_refs.len() == 2),
        "RoundTrip must claim both transfers"
    );

    let net = net_delta(&flow, a, AssetId::Erc20(token));
    assert_eq!(net, alloy_primitives::I256::ZERO, "net delta for user must be 0");

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn flashloan_transfers_exist_and_claimed() {
    let a = addr(1);
    let pool = addr(10);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, pool, a, AssetId::Erc20(token), 500, &h),
        transfer(1, a, pool, AssetId::Erc20(token), 500, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let claimed: std::collections::HashSet<usize> = primitives
        .iter()
        .flat_map(|p| p.transfer_refs.iter().map(|r| r.0))
        .collect();
    assert_eq!(claimed.len(), 2, "both transfers must be claimed");
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
