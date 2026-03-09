//! Liquidation invariant: collateral moves, debt closes, assets exchanged.
//! Expected: Exchange and/or SingleAssetOutflow; collateral transferred, borrower position reduced.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use paralens::engine::{AssetId, PrimitiveKind};
use paralens::{classify_semantic, StructuralRegime};
use paralens::SemanticStrategy;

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
        transfer(
            1,
            pool,
            liquidator,
            AssetId::Erc20(collateral_token),
            150,
            &h,
        ),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let has_exchange = primitives.iter().any(|p| p.kind == PrimitiveKind::Exchange);
    let has_outflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetOutflow);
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
        transfer(
            1,
            borrower,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(debt),
            100,
            &h,
        ),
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
            s.strategy == paralens::SemanticStrategy::Liquidation
                && s.gate_decision == paralens::GateDecision::Allowed
        }),
        "liquidation scorer should be gate-allowed in liquidation regime"
    );
}

#[test]
fn flash_liquidation_semantic_gate_allows_borrower_burn_pattern() {
    let liquidator = addr(1);
    let lender = addr(20);
    let borrower = addr(2);
    let pool = addr(10);
    let collateral = addr(0xca);
    let debt = addr(0xde);
    let flash = addr(0xfa);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, lender, liquidator, AssetId::Erc20(flash), 1_000, &h),
        transfer(1, liquidator, pool, AssetId::Erc20(debt), 300, &h),
        transfer(
            2,
            borrower,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(debt),
            300,
            &h,
        ),
        transfer(3, borrower, pool, AssetId::Erc20(collateral), 200, &h),
        transfer(4, pool, liquidator, AssetId::Erc20(collateral), 190, &h),
        transfer(5, liquidator, lender, AssetId::Erc20(flash), 1_000, &h),
    ];
    let (flow, primitives) = flow_and_primitives(&transfers);
    let semantic = classify_semantic(&flow, &primitives, liquidator, Some(&transfers));

    assert!(
        semantic.strategy_result.all_scores.iter().any(|s| {
            s.strategy == paralens::SemanticStrategy::FlashLoanLiquidation
                && s.gate_decision == paralens::GateDecision::Allowed
        }),
        "flash liquidation scorer should be allowed when non-initiator burn evidence exists"
    );
}

#[test]
fn liquidation_like_route_with_multi_hop_shape_still_allows_liquidation_family() {
    let liquidator = addr(1);
    let lender = addr(20);
    let borrower = addr(2);
    let pool_a = addr(10);
    let pool_b = addr(11);
    let collateral = addr(0xca);
    let debt = addr(0xde);
    let flash = addr(0xfa);
    let h = default_tx_hash();

    // Multi-hop looking flow, but includes borrower burn (debt close) + collateral seizure.
    let transfers = vec![
        transfer(0, lender, liquidator, AssetId::Erc20(flash), 1_000, &h),
        transfer(1, liquidator, pool_a, AssetId::Erc20(debt), 300, &h),
        transfer(
            2,
            borrower,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(debt),
            300,
            &h,
        ),
        transfer(3, borrower, pool_b, AssetId::Erc20(collateral), 200, &h),
        transfer(4, pool_b, liquidator, AssetId::Erc20(collateral), 195, &h),
        transfer(5, liquidator, lender, AssetId::Erc20(flash), 1_000, &h),
    ];
    let (flow, primitives) = flow_and_primitives(&transfers);
    let semantic = classify_semantic(&flow, &primitives, liquidator, Some(&transfers));

    let is_liquidation_family = matches!(
        semantic.semantic_strategy,
        Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation)
    );
    assert!(
        is_liquidation_family || semantic.decision_ambiguous,
        "liquidation-like multi-hop route should stay liquidation-family or explicit ambiguous"
    );
}

#[test]
fn proxy_routed_liquidation_pattern_remains_liquidation_family_or_ambiguous() {
    let liquidator = addr(1);
    let proxy = addr(99);
    let lender = addr(20);
    let borrower = addr(2);
    let pool = addr(10);
    let collateral = addr(0xca);
    let debt = addr(0xde);
    let flash = addr(0xfa);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, lender, liquidator, AssetId::Erc20(flash), 1_000, &h),
        transfer(1, liquidator, proxy, AssetId::Erc20(debt), 300, &h),
        transfer(2, proxy, pool, AssetId::Erc20(debt), 300, &h),
        transfer(
            3,
            borrower,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(debt),
            300,
            &h,
        ),
        transfer(4, pool, proxy, AssetId::Erc20(collateral), 205, &h),
        transfer(5, proxy, liquidator, AssetId::Erc20(collateral), 200, &h),
        transfer(6, liquidator, lender, AssetId::Erc20(flash), 1_000, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let semantic = classify_semantic(&flow, &primitives, liquidator, Some(&transfers));
    assert!(
        matches!(
            semantic.semantic_strategy,
            Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation)
        ) || semantic.decision_ambiguous,
        "proxy/delegatecall-like routing should preserve liquidation-family semantics or explicit ambiguity"
    );
}
