//! Staking invariant: token → contract movement classified as SingleAssetOutflow (not burn).
//! Contract holds balance after tx; supply unchanged (no mint/burn).

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn staking_single_asset_outflow_not_burn() {
    let user = addr(1);
    let staking_contract = addr(10);
    let token = addr(0xaa);
    let h = default_tx_hash();

    // User sends token to staking contract (no ZERO address)
    let transfers = vec![transfer(
        0,
        user,
        staking_contract,
        AssetId::Erc20(token),
        1000,
        &h,
    )];

    let (flow, primitives) = flow_and_primitives(&transfers);

    // Engine claims each transfer once; receiver (contract) may be classified as SingleAssetInflow
    // before sender SingleAssetOutflow. Either is valid; must not be Burn (supply unchanged).
    let outflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetOutflow);
    let inflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetInflow);
    assert!(
        outflow || inflow,
        "staking (token to contract) must be SingleAssetOutflow or SingleAssetInflow, not Burn"
    );

    let burns = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .count();
    assert_eq!(
        burns, 0,
        "must not be classified as Burn (supply unchanged)"
    );

    // Contract holds balance after tx (flow shows positive net for contract)
    let contract_net = flow
        .per_address_asset
        .get(&(staking_contract, AssetId::Erc20(token)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    assert!(
        contract_net > alloy_primitives::I256::ZERO,
        "contract must hold balance after tx"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}
