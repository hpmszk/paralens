//! Flashloan invariant: RoundTripSameAsset — borrow then repay same asset in same tx; net_delta(asset) == 0.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, net_delta,
    transfer,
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
    assert_eq!(
        net,
        alloy_primitives::I256::ZERO,
        "net delta for user must be 0"
    );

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

#[test]
fn flashloan_fee_bearing_round_trip_detected() {
    let a = addr(1);
    let pool = addr(10);
    let token = addr(0xaa);
    let h = default_tx_hash();

    // Borrow 1_000_000 and repay 1_000_900 (9 bps fee).
    let transfers = vec![
        transfer(0, pool, a, AssetId::Erc20(token), 1_000_000, &h),
        transfer(1, a, pool, AssetId::Erc20(token), 1_000_900, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let has_round_trip = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::RoundTripSameAsset);
    assert!(
        has_round_trip,
        "fee-bearing flashloan should still classify as RoundTripSameAsset"
    );
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn flashloan_via_proxy_lender_pair_still_round_trip() {
    let initiator = addr(1);
    let proxy = addr(2);
    let lender = addr(10);
    let token = addr(0xaa);
    let h = default_tx_hash();

    // Lender -> proxy -> initiator ... initiator -> proxy -> lender.
    let transfers = vec![
        transfer(0, lender, proxy, AssetId::Erc20(token), 1_000_000, &h),
        transfer(1, proxy, initiator, AssetId::Erc20(token), 1_000_000, &h),
        transfer(2, initiator, proxy, AssetId::Erc20(token), 1_000_900, &h),
        transfer(3, proxy, lender, AssetId::Erc20(token), 1_000_900, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let has_round_trip = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::RoundTripSameAsset);
    assert!(
        has_round_trip,
        "proxy-mediated flashloan path should retain round-trip primitive"
    );
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
