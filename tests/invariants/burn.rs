//! Burn invariant: supply decrease correctly classified as Burn (transfer to ZERO).
//! Prevents misclassification of gas as burn.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use alloy_primitives::Address;
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn burn_to_zero_classified_as_burn() {
    let zero = Address::ZERO;
    let user = addr(1);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![transfer(0, user, zero, AssetId::Erc20(token), 500, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let burns: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .collect();
    assert_eq!(burns.len(), 1, "must have exactly one Burn primitive");
    assert_eq!(burns[0].transfer_refs.len(), 1);
    assert_eq!(burns[0].involved_assets.len(), 1);

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn burn_total_supply_decrease_semantic() {
    let zero = Address::ZERO;
    let user = addr(1);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![transfer(0, user, zero, AssetId::Erc20(token), 100, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);

    assert!(
        primitives.iter().any(|p| p.kind == PrimitiveKind::Burn),
        "supply decrease (to ZERO) must be Burn"
    );
    let user_net = flow
        .per_address_asset
        .get(&(user, AssetId::Erc20(token)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    assert!(
        user_net < alloy_primitives::I256::ZERO,
        "user balance must decrease"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
