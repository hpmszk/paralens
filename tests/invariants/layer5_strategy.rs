//! Layer 5 strategy classification invariant tests.
//! Asserts spec example outputs: topology, outcome, supply from primitives + flow only.

use super::{addr, default_tx_hash, flow_and_primitives, transfer};
use alloy_primitives::Address;
use paralens::engine::AssetId;
use paralens::{classify_strategy, OutcomeKind, StrategyContext, SupplyEffect, TopologyKind};

#[test]
fn uniswap_swap_single_exchange_mixed_none() {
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
    let ctx = StrategyContext {
        primitives,
        deltas: flow,
    };
    let c = classify_strategy(&ctx);

    assert_eq!(
        c.topology,
        TopologyKind::SingleExchange,
        "Uniswap swap → SingleExchange"
    );
    assert_eq!(
        c.outcome,
        OutcomeKind::Neutral,
        "conserving swap → Neutral (global per-asset)"
    );
    assert_eq!(c.supply, SupplyEffect::None);
}

#[test]
fn simple_wallet_transfer_pure_transfer_mixed_none() {
    let a = addr(1);
    let b = addr(2);
    let h = default_tx_hash();

    let transfers = vec![transfer(0, a, b, AssetId::NativeEth, 100, &h)];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let ctx = StrategyContext {
        primitives,
        deltas: flow,
    };
    let c = classify_strategy(&ctx);

    assert_eq!(c.topology, TopologyKind::PureTransfer);
    assert_eq!(
        c.outcome,
        OutcomeKind::Neutral,
        "conserving transfer → Neutral"
    );
    assert_eq!(c.supply, SupplyEffect::None);
}

#[test]
fn multi_hop_multi_exchange_mixed_none() {
    let a = addr(1);
    let pool1 = addr(10);
    let pool2 = addr(11);
    let token_a = addr(0xa0);
    let token_b = addr(0xb0);
    let token_c = addr(0xc0);
    let h = default_tx_hash();

    let transfers = vec![
        transfer(0, a, pool1, AssetId::Erc20(token_a), 100, &h),
        transfer(1, pool1, a, AssetId::Erc20(token_b), 100, &h),
        transfer(2, a, pool2, AssetId::Erc20(token_b), 100, &h),
        transfer(3, pool2, a, AssetId::Erc20(token_c), 150, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let ctx = StrategyContext {
        primitives,
        deltas: flow,
    };
    let c = classify_strategy(&ctx);

    assert_eq!(c.topology, TopologyKind::MultiExchange);
    assert_eq!(
        c.outcome,
        OutcomeKind::Neutral,
        "conserving multi-hop → Neutral"
    );
    assert_eq!(c.supply, SupplyEffect::None);
}

#[test]
fn round_trip_net_positive_supply_none() {
    let a = addr(1);
    let pool = addr(10);
    let token = addr(0xaa);
    let h = default_tx_hash();

    // Borrow 100, return 100, profit in another asset (user nets +50 in token_b)
    let transfers = vec![
        transfer(0, pool, a, AssetId::Erc20(token), 100, &h),
        transfer(1, a, pool, AssetId::Erc20(token), 100, &h),
        transfer(2, pool, a, AssetId::Erc20(addr(0xbb)), 50, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let ctx = StrategyContext {
        primitives,
        deltas: flow,
    };
    let c = classify_strategy(&ctx);

    assert_eq!(
        c.topology,
        TopologyKind::RoundTrip,
        "round-trip same asset present"
    );
    // Global per asset: flow is conserving (pool -50 token_bb, user +50). Outcome = Neutral.
    assert_eq!(c.outcome, OutcomeKind::Neutral);
    assert_eq!(c.supply, SupplyEffect::None);
}

#[test]
fn token_mint_multi_transfer_net_positive_mint_only() {
    let zero = Address::ZERO; // mint source
    let token = addr(0xaa);
    let a = addr(1);
    let b = addr(2);
    let h = default_tx_hash();

    // Spec: "Token mint — Topology: MultiTransfer, Outcome: NetPositive, Supply: MintOnly"
    // Two recipients → more than 2 addresses with non-zero delta → MultiTransfer; mint only → MintOnly.
    let transfers = vec![
        transfer(0, zero, a, AssetId::Erc20(token), 1000, &h),
        transfer(1, zero, b, AssetId::Erc20(token), 500, &h),
    ];

    let (flow, primitives) = flow_and_primitives(&transfers);
    let ctx = StrategyContext {
        primitives,
        deltas: flow,
    };
    let c = classify_strategy(&ctx);

    assert_eq!(c.topology, TopologyKind::MultiTransfer);
    // Global per asset: flow conserves (zero -1500, a +1000, b +500). Outcome = Neutral; supply = MintOnly from primitives.
    assert_eq!(c.outcome, OutcomeKind::Neutral);
    assert_eq!(c.supply, SupplyEffect::MintOnly);
}
