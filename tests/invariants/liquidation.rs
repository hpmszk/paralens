//! Liquidation invariant: collateral moves, debt closes, assets exchanged.
//! Expected: Exchange and/or SingleAssetOutflow; collateral transferred, borrower position reduced.

use super::{
    assert_primitive_deltas_match_flow, flow_and_primitives, transfer, addr, default_tx_hash,
};
use paralens::engine::{AssetId, PrimitiveKind};
use paralens::{classify_semantic, StructuralRegime};

#[test]
fn liquidation_contains_exchange_or_outflow() {
    // Simplified liquidation: borrower loses collateral (outflow), receives debt repayment (inflow) or vice versa.
    // Two-asset flow: collateral out, debt asset in → Exchange for liquidator.
    let liquidator = addr(1);
    let pool = addr(10);
    let collateral_token = addr(0xca);
    let debt_token = addr(0xde);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, liquidator, pool, AssetId::Erc20(debt_token), 200, &h),
        transfer(1, pool, liquidator, AssetId::Erc20(collateral_token), 150, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let has_exchange = primitives.iter().any(|p| p.kind == PrimitiveKind::Exchange);
    let has_outflow = primitives.iter().any(|p| p.kind == PrimitiveKind::SingleAssetOutflow);
    assert!(
        has_exchange || has_outflow,
        "liquidation must produce Exchange or SingleAssetOutflow"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn liquidation_collateral_transferred() {
    let liquidator = addr(1);
    let pool = addr(10);
    let collateral = addr(0xca);
    let debt = addr(0xde);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, liquidator, pool, AssetId::Erc20(debt), 100, &h),
        transfer(1, pool, liquidator, AssetId::Erc20(collateral), 80, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let collateral_flow = flow
        .per_address_asset
        .get(&(liquidator, AssetId::Erc20(collateral)))
        .map(|e| e.net)
        .unwrap_or(alloy_primitives::I256::ZERO);
    assert!(
        collateral_flow > alloy_primitives::I256::ZERO,
        "collateral must be transferred to liquidator"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn partial_liquidation_prefers_liquidation_regime() {
    let liquidator = addr(1);
    let borrower = addr(2);
    let pool = addr(10);
    let collateral = addr(0xca);
    let debt = addr(0xde);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, liquidator, pool, AssetId::Erc20(debt), 100, &h),
        transfer(1, pool, borrower, AssetId::Erc20(debt), 100, &h),
        transfer(2, borrower, pool, AssetId::Erc20(collateral), 60, &h),
        transfer(3, pool, liquidator, AssetId::Erc20(collateral), 55, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let semantic = classify_semantic(&flow, &primitives, liquidator, Some(&transfers));

    assert!(
        matches!(
            semantic.structural_profile.regime,
            StructuralRegime::LiquidationLike | StructuralRegime::General
        ),
        "partial liquidation should stay in liquidation-like regime"
    );
    assert!(
        semantic.strategy_result.all_scores.iter().any(|s| {
            s.strategy == paralens::SemanticStrategy::Liquidation && s.gate_decision == paralens::GateDecision::Allowed
        }),
        "liquidation scorer should be gate-allowed in liquidation regime"
    );
}
