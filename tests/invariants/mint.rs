//! Mint invariant: supply increase correctly classified as Mint.
//! Setup: transfer from ZERO to non-ZERO.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use alloy_primitives::Address;
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn mint_from_zero_classified_as_mint() {
    let zero = Address::ZERO;
    let user = addr(1);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![transfer(0, zero, user, AssetId::Erc20(token), 1000, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let mints: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .collect();
    assert_eq!(mints.len(), 1, "must have exactly one Mint primitive");
    assert_eq!(mints[0].transfer_refs.len(), 1);
    assert_eq!(mints[0].involved_assets.len(), 1);

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn mint_total_supply_increase_semantic() {
    let zero = Address::ZERO;
    let user = addr(1);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![transfer(0, zero, user, AssetId::Erc20(token), 500, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);

    assert!(
        primitives.iter().any(|p| p.kind == PrimitiveKind::Mint),
        "supply increase (from ZERO) must be Mint"
    );
    let user_net = flow
        .per_address_asset
        .get(&(user, AssetId::Erc20(token)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    assert!(
        user_net > alloy_primitives::I256::ZERO,
        "user balance must increase (total_supply_after > total_supply_before semantic)"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
