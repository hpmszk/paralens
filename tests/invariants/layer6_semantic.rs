//! Layer 6A — Semantic strategy (label-free) adversarial tests.
//!
//! Tests: SpotTrade, OneSidedOutflow, and detection order.
//! FlashLoan* strategies require Mint + RoundTrip + Exchange/Burn patterns; see replay fixtures.

use super::{addr, default_tx_hash, flow_and_primitives, transfer};
use paralens::engine::AssetId;
use paralens::semantic::{
    build_economic_context, classify_semantic, infer_strategy_from_economic, SemanticStrategy,
};
use paralens::StructuralRegime;

#[test]
fn spot_trade_single_exchange_no_mint_burn() {
    let initiator = addr(1);
    let pool = addr(10);
    let token_a = addr(0xaa);
    let token_b = addr(0xbb);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, initiator, pool, AssetId::Erc20(token_a), 100, &h),
        transfer(1, pool, initiator, AssetId::Erc20(token_b), 50, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let economic_ctx = build_economic_context(&flow, &primitives, initiator, None);
    let strategy = infer_strategy_from_economic(&economic_ctx);

    assert_eq!(
        strategy,
        Some(SemanticStrategy::SpotTrade),
        "Exactly one Exchange, no mint/burn, two assets => SpotTrade"
    );
}

#[test]
fn one_sided_outflow_remains_without_bridge_counterparty() {
    let initiator = addr(1);
    let other = addr(99);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![transfer(
        0,
        initiator,
        other,
        AssetId::Erc20(token),
        1000,
        &h,
    )];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));

    assert_eq!(
        classification.semantic_strategy,
        Some(SemanticStrategy::OneSidedOutflow),
        "SingleAssetOutflow + initiator net negative => OneSidedOutflow"
    );
    assert_eq!(classification.counterparty_addresses.len(), 1);
    assert_eq!(classification.counterparty_addresses[0], other);
}

#[test]
fn relay_routing_exposes_execution_graph_metadata() {
    let initiator = addr(1);
    let router = addr(9);
    let pool_a = addr(10);
    let pool_b = addr(11);
    let token_a = addr(0xaa);
    let token_b = addr(0xbb);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, initiator, router, AssetId::Erc20(token_a), 1000, &h),
        transfer(1, router, pool_a, AssetId::Erc20(token_a), 1000, &h),
        transfer(2, pool_a, pool_b, AssetId::Erc20(token_b), 980, &h),
        transfer(3, pool_b, initiator, AssetId::Erc20(token_b), 970, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));

    assert!(classification.execution_graph.component_count >= 1);
    assert!(classification.execution_graph.largest_component_size >= 4);
    assert!(classification
        .execution_graph
        .relay_like_addresses
        .contains(&router));
    assert!(
        matches!(
            classification.structural_profile.regime,
            StructuralRegime::ExchangeOnly | StructuralRegime::General
        ),
        "relay-routed swaps should remain in exchange/general regimes"
    );
}

#[test]
fn redeem_like_flash_pattern_never_labels_flash_liquidation() {
    let initiator = addr(1);
    let lender = addr(20);
    let protocol = addr(30);
    let token = addr(0xaa);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, lender, initiator, AssetId::Erc20(token), 1_000, &h),
        transfer(1, initiator, protocol, AssetId::Erc20(token), 1_000, &h),
        transfer(2, protocol, initiator, AssetId::Erc20(token), 1_010, &h),
        transfer(3, initiator, lender, AssetId::Erc20(token), 1_000, &h),
        transfer(
            4,
            initiator,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(token),
            10,
            &h,
        ),
        transfer(
            5,
            alloy_primitives::Address::ZERO,
            initiator,
            AssetId::Erc20(token),
            10,
            &h,
        ),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::FlashLoanLiquidation),
        "redeem-like flash patterns must not be forced into flash liquidation"
    );
    assert!(
        classification.strategy_result.all_scores.iter().any(|s| {
            s.strategy == SemanticStrategy::FlashLoanLiquidation
                && !matches!(s.gate_decision, paralens::GateDecision::Allowed)
        }),
        "flash liquidation scorer should be gate-blocked by semantic evidence"
    );
}

#[test]
fn mev_inventory_build_leg_not_labeled_arbitrage() {
    let initiator = addr(1);
    let pool_a = addr(10);
    let pool_b = addr(11);
    let usdc = addr(0xa1);
    let weth = addr(0xa2);
    let token_x = addr(0xa3);
    let h = default_tx_hash();

    // Single tx leg that accumulates inventory (USDC -> {WETH, TOKEN_X}) with no cycle closure.
    let transfers = vec![
        transfer(0, initiator, pool_a, AssetId::Erc20(usdc), 1_200, &h),
        transfer(1, pool_a, initiator, AssetId::Erc20(weth), 600, &h),
        transfer(2, initiator, pool_b, AssetId::Erc20(usdc), 800, &h),
        transfer(3, pool_b, initiator, AssetId::Erc20(token_x), 700, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::Arbitrage),
        "inventory-build legs without route closure should not be labeled as arbitrage"
    );
}

#[test]
fn relay_routed_single_hop_not_labeled_spot_trade() {
    let initiator = addr(1);
    let router = addr(9);
    let pool = addr(10);
    let usdc = addr(0xa1);
    let weth = addr(0xa2);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, initiator, router, AssetId::Erc20(usdc), 1_000, &h),
        transfer(1, router, pool, AssetId::Erc20(usdc), 1_000, &h),
        transfer(2, pool, router, AssetId::Erc20(weth), 980, &h),
        transfer(3, router, initiator, AssetId::Erc20(weth), 970, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::SpotTrade),
        "relay-only exchange participation should not force SpotTrade"
    );
}

#[test]
fn arbitrage_with_unrelated_burn_is_not_forced_into_liquidation() {
    let initiator = addr(1);
    let pool_a = addr(10);
    let pool_b = addr(11);
    let borrower = addr(3);
    let sold = addr(0xa1);
    let mid = addr(0xa2);
    let bought = addr(0xa3);
    let unrelated_debt = addr(0xdd);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, initiator, pool_a, AssetId::Erc20(sold), 1_000, &h),
        transfer(1, pool_a, initiator, AssetId::Erc20(mid), 1_100, &h),
        transfer(2, initiator, pool_b, AssetId::Erc20(mid), 1_100, &h),
        transfer(3, pool_b, initiator, AssetId::Erc20(bought), 1_150, &h),
        transfer(
            4,
            borrower,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(unrelated_debt),
            500,
            &h,
        ),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::Liquidation),
        "arbitrage path with unrelated burn should not become liquidation"
    );
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::FlashLoanLiquidation),
        "arbitrage path with unrelated burn should not become flash liquidation"
    );
}

#[test]
fn bridge_like_mint_burn_flow_is_not_labeled_liquidation() {
    let initiator = addr(1);
    let bridge = addr(50);
    let wrapped = addr(0xb1);
    let canonical = addr(0xb2);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, initiator, bridge, AssetId::Erc20(wrapped), 1_000, &h),
        transfer(
            1,
            bridge,
            alloy_primitives::Address::ZERO,
            AssetId::Erc20(wrapped),
            1_000,
            &h,
        ),
        transfer(
            2,
            alloy_primitives::Address::ZERO,
            initiator,
            AssetId::Erc20(canonical),
            995,
            &h,
        ),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::Liquidation),
        "bridge mint/burn should not trigger liquidation"
    );
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::FlashLoanLiquidation),
        "bridge mint/burn should not trigger flash liquidation"
    );
}

#[test]
fn fee_on_transfer_like_loss_does_not_trigger_liquidation() {
    let initiator = addr(1);
    let pool = addr(10);
    let token_in = addr(0xf1);
    let token_out = addr(0xf2);
    let h = default_tx_hash();

    // Apparent loss due to transfer-fee style behavior.
    let transfers = vec![
        transfer(0, initiator, pool, AssetId::Erc20(token_in), 1_000, &h),
        transfer(1, pool, initiator, AssetId::Erc20(token_out), 940, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let classification = classify_semantic(&flow, &primitives, initiator, Some(&transfers));
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::Liquidation),
        "fee-on-transfer style net loss is not liquidation evidence"
    );
    assert_ne!(
        classification.semantic_strategy,
        Some(SemanticStrategy::FlashLoanLiquidation),
        "fee-on-transfer style net loss is not flash liquidation evidence"
    );
}
