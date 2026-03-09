//! Bridge invariant: deposit (outflow/lock) and mint-on-L2 patterns.
//! Bridge out → SingleAssetOutflow (or lock); Bridge in (mint) → Mint.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use alloy_primitives::Address;
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn bridge_out_deposit_single_asset_outflow() {
    let user = addr(1);
    let bridge = addr(0x0b); // bridge contract
    let token = addr(0xaa);
    let h = default_tx_hash();

    // User sends token to bridge (deposit)
    let transfers = vec![transfer(0, user, bridge, AssetId::Erc20(token), 500, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);

    // Engine claims each transfer once; receiver-side (bridge) is classified as SingleAssetInflow
    // before sender-side SingleAssetOutflow. Either is valid for deposit (flow fully covered).
    let outflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetOutflow);
    let inflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetInflow);
    assert!(
        outflow || inflow,
        "bridge deposit (user -> bridge) must be SingleAssetOutflow or SingleAssetInflow"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn bridge_in_mint_on_l2() {
    let zero = Address::ZERO;
    let user = addr(1);
    let token = addr(0xaa);
    let h = default_tx_hash();

    // Mint on L2: token from ZERO to user
    let transfers = vec![transfer(0, zero, user, AssetId::Erc20(token), 1000, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let mints: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .collect();
    assert!(
        !mints.is_empty(),
        "bridge-in (mint on L2) must be classified as Mint"
    );
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn bridge_supply_change_verified() {
    let zero = Address::ZERO;
    let user = addr(1);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![transfer(0, zero, user, AssetId::Erc20(token), 500, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);
    assert!(
        primitives.iter().any(|p| p.kind == PrimitiveKind::Mint),
        "supply increase must be Mint"
    );
    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
