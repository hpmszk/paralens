//! Layer 6A — Semantic strategy (label-free) adversarial tests.
//!
//! Tests: SpotTrade, OneSidedOutflow, and detection order.
//! FlashLoan* strategies require Mint + RoundTrip + Exchange/Burn patterns; see replay fixtures.

use super::{flow_and_primitives, transfer, addr, default_tx_hash};
use paralens::engine::AssetId;
use paralens::semantic::{
    build_economic_context, classify_semantic, infer_strategy_from_economic,
    SemanticStrategy,
};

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
    let economic_ctx = build_economic_context(&flow, &primitives, initiator);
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

    let transfers = vec![transfer(0, initiator, other, AssetId::Erc20(token), 1000, &h)];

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
