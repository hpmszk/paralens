//! SCORE v2 cross-competition matrix tests.

use alloy_primitives::{Address, I256, U256};
use paralens::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};
use paralens::semantic::scorer::score_all;
use paralens::{
    classify_semantic, classify_strategy, ScoringContext, SemanticStrategy, StrategyContext,
    StrategyScore,
};

fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}
fn make_flow(e: Vec<((Address, AssetId), FlowEntry)>) -> FlowState {
    FlowState {
        per_address_asset: e.into_iter().collect(),
        flow_hash: [0u8; 32],
        conservation_warnings: vec![],
    }
}
fn fe(gi: u64, go: u64) -> FlowEntry {
    let i = U256::from(gi);
    let o = U256::from(go);
    FlowEntry {
        gross_in: i,
        gross_out: o,
        net: I256::from_raw(i).saturating_sub(I256::from_raw(o)),
    }
}
fn score_for(s: &[StrategyScore], st: SemanticStrategy) -> &StrategyScore {
    s.iter().find(|x| x.strategy == st).unwrap()
}
fn sctx<'a>(flow: &'a FlowState, prims: &'a [Primitive], initiator: Address) -> ScoringContext<'a> {
    let profile = classify_strategy(&StrategyContext {
        primitives: prims.to_vec(),
        deltas: flow.clone(),
    });
    ScoringContext::new(flow, prims, &[], initiator, initiator, profile.regime)
}
fn assert_winner(scores: &[StrategyScore], expected: SemanticStrategy) {
    let a: Vec<_> = scores.iter().filter(|s| s.eligible).collect();
    assert!(!a.is_empty(), "Nothing activated; expected {expected:?}");
    let p = a
        .iter()
        .max_by(|a, b| {
            a.activation_strength
                .cmp(&b.activation_strength)
                .then(b.tiebreak_rank.cmp(&a.tiebreak_rank))
        })
        .unwrap();
    assert_eq!(
        p.strategy, expected,
        "Expected {expected:?}, got {:?} (s={}, str={})",
        p.strategy, p.score, p.activation_strength
    );
}
fn assert_not_eligible(scores: &[StrategyScore], st: SemanticStrategy) {
    let s = score_for(scores, st);
    assert!(
        !s.eligible,
        "Expected {st:?} to be ineligible, got score={}, threshold={}, gate={:?}",
        s.score, s.threshold, s.gate_decision
    );
}

#[test]
fn spot_trade_wins() {
    let u = addr(1);
    let p = addr(2);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let flow = make_flow(vec![
        ((u, a), fe(0, 1_000_000)),
        ((u, b), fe(500, 0)),
        ((p, a), fe(1_000_000, 0)),
        ((p, b), fe(0, 500)),
    ]);
    let prims = vec![Primitive::new(
        PrimitiveKind::Exchange,
        vec![u, p],
        vec![a, b],
        vec![],
    )];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::SpotTrade,
    );
}
#[test]
fn outflow_wins() {
    let u = addr(1);
    let r = addr(2);
    let a = AssetId::NativeEth;
    let flow = make_flow(vec![((u, a), fe(0, 1000)), ((r, a), fe(1000, 0))]);
    let prims = vec![Primitive::new(
        PrimitiveKind::SingleAssetOutflow,
        vec![u],
        vec![a],
        vec![],
    )];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::OneSidedOutflow,
    );
}
#[test]
fn wrap_wins() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xcc));
    let flow = make_flow(vec![((u, a), fe(0, 1000)), ((u, b), fe(1000, 0))]);
    let prims = vec![Primitive::new(
        PrimitiveKind::Exchange,
        vec![u],
        vec![a, b],
        vec![],
    )];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::Wrap,
    );
}
#[test]
fn unwrap_wins() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xcc));
    let flow = make_flow(vec![((u, a), fe(1000, 0)), ((u, b), fe(0, 1000))]);
    let prims = vec![Primitive::new(
        PrimitiveKind::Exchange,
        vec![u],
        vec![a, b],
        vec![],
    )];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::Unwrap,
    );
}
#[test]
fn borrow_wins() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xdd));
    let flow = make_flow(vec![
        ((u, a), fe(0, 1000)),
        ((u, b), fe(500, 0)),
        ((Address::ZERO, b), fe(0, 500)),
    ]);
    let prims = vec![
        Primitive::new(PrimitiveKind::Mint, vec![Address::ZERO, u], vec![b], vec![]),
        Primitive::new(PrimitiveKind::SingleAssetOutflow, vec![u], vec![a], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::Borrow,
    );
}
#[test]
fn repay_wins() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xdd));
    let flow = make_flow(vec![
        ((u, a), fe(0, 1000)),
        ((u, b), fe(0, 500)),
        ((Address::ZERO, b), fe(500, 0)),
    ]);
    let prims = vec![
        Primitive::new(PrimitiveKind::Burn, vec![u, Address::ZERO], vec![b], vec![]),
        Primitive::new(PrimitiveKind::SingleAssetOutflow, vec![u], vec![a], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::Repay,
    );
}
#[test]
fn lp_provision_wins() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let lp = AssetId::Erc20(addr(0xbb));
    let flow = make_flow(vec![
        ((u, a), fe(0, 1000)),
        ((u, b), fe(0, 500)),
        ((u, lp), fe(100, 0)),
        ((Address::ZERO, lp), fe(0, 100)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::Mint,
            vec![Address::ZERO, u],
            vec![lp],
            vec![],
        ),
        Primitive::new(PrimitiveKind::SingleAssetOutflow, vec![u], vec![a], vec![]),
        Primitive::new(PrimitiveKind::SingleAssetOutflow, vec![u], vec![b], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::LiquidityProvision,
    );
}
#[test]
fn lp_removal_wins() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let lp = AssetId::Erc20(addr(0xbb));
    let flow = make_flow(vec![
        ((u, a), fe(1000, 0)),
        ((u, b), fe(500, 0)),
        ((u, lp), fe(0, 100)),
        ((Address::ZERO, lp), fe(100, 0)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::Burn,
            vec![u, Address::ZERO],
            vec![lp],
            vec![],
        ),
        Primitive::new(PrimitiveKind::SingleAssetInflow, vec![u], vec![a], vec![]),
        Primitive::new(PrimitiveKind::SingleAssetInflow, vec![u], vec![b], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::LiquidityRemoval,
    );
}
#[test]
fn liquidation_wins() {
    let u = addr(1);
    let other = addr(3);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let debt = AssetId::Erc20(addr(0xdd));
    let flow = make_flow(vec![
        ((u, a), fe(0, 1000)),
        ((u, b), fe(1200, 0)),
        ((u, debt), fe(0, 500)),
        ((other, b), fe(0, 1200)),
        ((other, debt), fe(0, 500)),
        ((Address::ZERO, debt), fe(500, 0)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::Burn,
            vec![other, Address::ZERO],
            vec![debt],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u], vec![a, b, debt], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::Liquidation,
    );
}
#[test]
fn arbitrage_wins() {
    let u = addr(1);
    let p1 = addr(10);
    let p2 = addr(11);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let flow = make_flow(vec![
        ((u, a), fe(1100, 1000)),
        ((u, b), fe(500, 600)),
        ((p1, a), fe(1000, 0)),
        ((p1, b), fe(0, 500)),
        ((p2, a), fe(0, 1100)),
        ((p2, b), fe(600, 0)),
    ]);
    let prims = vec![
        Primitive::new(PrimitiveKind::Exchange, vec![u, p1], vec![a, b], vec![]),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p2], vec![a, b], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::Arbitrage,
    );
}

/// Fee-style sink with large swap-correlated inflow must not dominate `profit_actor` on a cycle.
#[test]
fn fee_vault_positive_net_is_not_profit_actor_on_multi_exchange_cycle() {
    let u = addr(1);
    let p1 = addr(10);
    let p2 = addr(11);
    let vault = addr(99);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let flow = make_flow(vec![
        ((u, a), fe(1100, 1000)),
        ((u, b), fe(500, 600)),
        ((p1, a), fe(1000, 0)),
        ((p1, b), fe(0, 500)),
        ((p2, a), fe(0, 1100)),
        ((p2, b), fe(600, 0)),
        ((vault, b), fe(1_000_000, 0)),
    ]);
    let prims = vec![
        Primitive::new(PrimitiveKind::Exchange, vec![u, p1], vec![a, b], vec![]),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p2], vec![a, b], vec![]),
    ];
    let ctx = sctx(&flow, &prims, u);
    assert_eq!(ctx.profit_actor, Some(u));
    assert_ne!(ctx.profit_actor, Some(vault));

    let sem = classify_semantic(&flow, &prims, u, None);
    assert_eq!(sem.tx_roles.profit_actor, Some(u));
    assert_ne!(sem.tx_roles.profit_actor, Some(vault));
}
#[test]
fn flash_arb_wins() {
    let u = addr(1);
    let p1 = addr(10);
    let p2 = addr(11);
    let lender = addr(20);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let fl = AssetId::Erc20(addr(0xff));
    let flow = make_flow(vec![
        ((u, a), fe(50, 0)),
        ((u, b), fe(500, 600)),
        ((lender, fl), fe(10000, 10000)),
        ((p1, a), fe(0, 50)),
        ((p1, b), fe(600, 0)),
        ((p2, b), fe(0, 500)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![u, lender],
            vec![fl],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p1], vec![a, b], vec![]),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p2], vec![b], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::FlashLoanArbitrage,
    );
}
#[test]
fn flash_liq_wins() {
    let u = addr(1);
    let lender = addr(20);
    let other = addr(3);
    let a = AssetId::NativeEth;
    let debt = AssetId::Erc20(addr(0xdd));
    let fl = AssetId::Erc20(addr(0xff));
    let flow = make_flow(vec![
        ((u, a), fe(200, 0)),
        ((u, debt), fe(0, 500)),
        ((lender, fl), fe(10000, 10000)),
        ((other, debt), fe(0, 500)),
        ((Address::ZERO, debt), fe(500, 0)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![u, lender],
            vec![fl],
            vec![],
        ),
        Primitive::new(
            PrimitiveKind::Burn,
            vec![other, Address::ZERO],
            vec![debt],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u], vec![a, fl, debt], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::FlashLoanLiquidation,
    );
}

#[test]
fn redeem_like_flash_blocks_flash_liquidation() {
    let u = addr(1);
    let lender = addr(20);
    let token = AssetId::Erc20(addr(0xaa));
    let flow = make_flow(vec![((u, token), fe(1000, 990))]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![u, lender],
            vec![token],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u], vec![token], vec![]),
        Primitive::new(
            PrimitiveKind::Mint,
            vec![Address::ZERO, u],
            vec![token],
            vec![],
        ),
        Primitive::new(
            PrimitiveKind::Burn,
            vec![u, Address::ZERO],
            vec![token],
            vec![],
        ),
    ];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    let fl = score_for(&scores, SemanticStrategy::FlashLoanLiquidation);
    assert_eq!(
        fl.gate_decision,
        paralens::GateDecision::Blocked("redeem_like_burn_not_liquidation")
    );
}

#[test]
fn liquidation_without_non_initiator_burn_is_blocked() {
    let u = addr(1);
    let debt = AssetId::Erc20(addr(0xdd));
    let flow = make_flow(vec![((u, debt), fe(0, 500))]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::Burn,
            vec![u, Address::ZERO],
            vec![debt],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u], vec![debt], vec![]),
    ];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    let liq = score_for(&scores, SemanticStrategy::Liquidation);
    assert_eq!(
        liq.gate_decision,
        paralens::GateDecision::Blocked("missing_liquidation_protocol_semantics")
    );
}
#[test]
fn flash_leverage_wins() {
    let u = addr(1);
    let lender = addr(20);
    let a = AssetId::NativeEth;
    let debt = AssetId::Erc20(addr(0xdd));
    let fl = AssetId::Erc20(addr(0xff));
    let flow = make_flow(vec![
        ((u, a), fe(0, 500)),
        ((u, debt), fe(300, 0)),
        ((lender, fl), fe(10000, 10000)),
        ((Address::ZERO, debt), fe(0, 300)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![u, lender],
            vec![fl],
            vec![],
        ),
        Primitive::new(
            PrimitiveKind::Mint,
            vec![Address::ZERO, u],
            vec![debt],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u], vec![a, fl], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::FlashLoanLeverage,
    );
}
#[test]
fn leverage_loop_wins() {
    let u = addr(1);
    let p1 = addr(10);
    let p2 = addr(11);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let debt = AssetId::Erc20(addr(0xdd));
    let flow = make_flow(vec![
        ((u, a), fe(0, 1000)),
        ((u, b), fe(500, 0)),
        ((u, debt), fe(300, 0)),
        ((Address::ZERO, debt), fe(0, 300)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::Mint,
            vec![Address::ZERO, u],
            vec![debt],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p1], vec![a, b], vec![]),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p2], vec![b], vec![]),
    ];
    assert_winner(
        &score_all(&sctx(&flow, &prims, u)).all_scores,
        SemanticStrategy::LeverageLoop,
    );
}

// Cross-competition: flash vs non-flash
#[test]
fn flash_arb_dominates_arb() {
    let u = addr(1);
    let p1 = addr(10);
    let p2 = addr(11);
    let lender = addr(20);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xaa));
    let fl = AssetId::Erc20(addr(0xff));
    let flow = make_flow(vec![
        ((u, a), fe(50, 0)),
        ((u, b), fe(500, 600)),
        ((lender, fl), fe(10000, 10000)),
        ((p1, a), fe(0, 50)),
        ((p1, b), fe(600, 0)),
        ((p2, b), fe(0, 500)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![u, lender],
            vec![fl],
            vec![],
        ),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p1], vec![a, b], vec![]),
        Primitive::new(PrimitiveKind::Exchange, vec![u, p2], vec![b], vec![]),
    ];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    let fa = score_for(&scores, SemanticStrategy::FlashLoanArbitrage);
    let arb = score_for(&scores, SemanticStrategy::Arbitrage);
    assert!(fa.eligible && fa.activation_strength > arb.activation_strength);
}

// Hard invariants
#[test]
fn wrap_beats_spot_on_parity() {
    let u = addr(1);
    let a = AssetId::NativeEth;
    let b = AssetId::Erc20(addr(0xcc));
    let flow = make_flow(vec![((u, a), fe(0, 1000)), ((u, b), fe(1000, 0))]);
    let prims = vec![Primitive::new(
        PrimitiveKind::Exchange,
        vec![u],
        vec![a, b],
        vec![],
    )];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    assert!(
        score_for(&scores, SemanticStrategy::Wrap).activation_strength
            >= score_for(&scores, SemanticStrategy::SpotTrade).activation_strength
    );
}
#[test]
fn empty_tx_activates_nothing() {
    let flow = make_flow(vec![]);
    assert!(score_all(&sctx(&flow, &[], addr(1))).activated.is_empty());
}

#[test]
fn unrelated_non_initiator_burn_plus_exchange_does_not_activate_liquidation_family() {
    let u = addr(1);
    let pool = addr(9);
    let borrower = addr(3);
    let sold = AssetId::Erc20(addr(0xa1));
    let bought = AssetId::Erc20(addr(0xa2));
    let unrelated_debt = AssetId::Erc20(addr(0xdd));
    let flow = make_flow(vec![
        ((u, sold), fe(0, 1_000)),
        ((u, bought), fe(1_200, 0)),
        ((pool, sold), fe(1_000, 0)),
        ((pool, bought), fe(0, 1_200)),
        ((borrower, unrelated_debt), fe(0, 500)),
        ((Address::ZERO, unrelated_debt), fe(500, 0)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::Exchange,
            vec![u, pool],
            vec![sold, bought],
            vec![],
        ),
        Primitive::new(
            PrimitiveKind::Burn,
            vec![borrower, Address::ZERO],
            vec![unrelated_debt],
            vec![],
        ),
    ];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    assert_not_eligible(&scores, SemanticStrategy::Liquidation);
    assert_not_eligible(&scores, SemanticStrategy::FlashLoanLiquidation);
}

#[test]
fn flash_round_trip_noise_with_single_exchange_does_not_activate_flash_arb() {
    let u = addr(1);
    let lender = addr(20);
    let pool = addr(9);
    let flash_asset = AssetId::Erc20(addr(0xff));
    let sold = AssetId::Erc20(addr(0xa1));
    let bought = AssetId::Erc20(addr(0xa2));
    let flow = make_flow(vec![
        ((u, sold), fe(0, 1_000)),
        ((u, bought), fe(1_100, 0)),
        ((lender, flash_asset), fe(10_000, 10_000)),
    ]);
    let prims = vec![
        Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![u, lender],
            vec![flash_asset],
            vec![],
        ),
        Primitive::new(
            PrimitiveKind::Exchange,
            vec![u, pool],
            vec![sold, bought],
            vec![],
        ),
    ];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    assert_not_eligible(&scores, SemanticStrategy::FlashLoanArbitrage);
}

#[test]
fn relay_only_exchange_does_not_drive_spot_trade_or_arbitrage() {
    let u = addr(1);
    let router = addr(8);
    let pool = addr(9);
    let usdc = AssetId::Erc20(addr(0xa1));
    let weth = AssetId::Erc20(addr(0xa2));
    let flow = make_flow(vec![
        ((u, usdc), fe(0, 1_000)),
        ((u, weth), fe(970, 0)),
        ((router, usdc), fe(1_000, 1_000)),
        ((router, weth), fe(980, 970)),
        ((pool, usdc), fe(1_000, 0)),
        ((pool, weth), fe(0, 980)),
    ]);
    let prims = vec![Primitive::new(
        PrimitiveKind::Exchange,
        vec![router, pool],
        vec![usdc, weth],
        vec![],
    )];
    let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
    assert_not_eligible(&scores, SemanticStrategy::SpotTrade);
    assert_not_eligible(&scores, SemanticStrategy::Arbitrage);
}

// #[test]
// fn mev_inventory_build_leg_without_cycle_does_not_activate_arbitrage() {
//     let u = addr(1);
//     let p1 = addr(10);
//     let p2 = addr(11);
//     let usdc = AssetId::Erc20(addr(0xa1));
//     let weth = AssetId::Erc20(addr(0xa2));
//     let token_x = AssetId::Erc20(addr(0xa3));
//     let flow = make_flow(vec![
//         ((u, usdc), fe(0, 2_000)),
//         ((u, weth), fe(600, 0)),
//         ((u, token_x), fe(700, 0)),
//         ((p1, usdc), fe(1_200, 0)),
//         ((p1, weth), fe(0, 600)),
//         ((p2, usdc), fe(800, 0)),
//         ((p2, token_x), fe(0, 700)),
//     ]);
//     let prims = vec![
//         Primitive::new(PrimitiveKind::Exchange, vec![u, p1], vec![usdc, weth], vec![]),
//         Primitive::new(PrimitiveKind::Exchange, vec![u, p2], vec![usdc, token_x], vec![]),
//     ];
//     let scores = score_all(&sctx(&flow, &prims, u)).all_scores;
//     assert_not_eligible(&scores, SemanticStrategy::Arbitrage);
// }
