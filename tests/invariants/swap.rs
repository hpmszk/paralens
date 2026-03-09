//! Swap invariant: Asset A out, Asset B in, classified as Exchange.
//! Pipeline: load/simulate swap → transfers → flow → classifier → assert Exchange, deltas balanced.

use super::{
    addr, assert_primitive_deltas_match_flow, default_tx_hash, flow_and_primitives, transfer,
};
use paralens::engine::{AssetId, PrimitiveKind};

#[test]
fn swap_two_assets_exchange_detected() {
    let a = addr(1);
    let pool = addr(10);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, a, pool, AssetId::Erc20(token_a), 100, &h),
        transfer(1, pool, a, AssetId::Erc20(token_b), 200, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);

    let exchange: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .collect();
    assert!(!exchange.is_empty(), "swap must be classified as Exchange");
    assert!(
        exchange.iter().any(|p| p.involved_assets.len() >= 2),
        "Exchange must involve at least 2 assets"
    );

    let count_assets_out = transfers
        .iter()
        .filter(|t| t.from == a)
        .map(|t| t.asset)
        .collect::<std::collections::HashSet<_>>()
        .len();
    let count_assets_in = transfers
        .iter()
        .filter(|t| t.to == a)
        .map(|t| t.asset)
        .collect::<std::collections::HashSet<_>>()
        .len();
    assert!(count_assets_out >= 1, "must have at least one asset out");
    assert!(count_assets_in >= 1, "must have at least one asset in");
    assert!(
        count_assets_out != count_assets_in || token_a != token_b,
        "assets out != assets in (different assets)"
    );

    assert_primitive_deltas_match_flow(&flow, &transfers, &primitives);
}

#[test]
fn swap_deterministic() {
    let a = addr(1);
    let pool = addr(10);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, a, pool, AssetId::Erc20(token_a), 100, &h),
        transfer(1, pool, a, AssetId::Erc20(token_b), 200, &h),
    ];

    let (flow, p1) = flow_and_primitives(&transfers);
    let (_, p2) = flow_and_primitives(&transfers);

    assert_eq!(p1.len(), p2.len(), "classification must be deterministic");
    let h1 = paralens::classification_hash(&flow, &p1, &transfers);
    let h2 = paralens::classification_hash(&flow, &p2, &transfers);
    assert_eq!(h1, h2, "classification hash must be deterministic");
}
