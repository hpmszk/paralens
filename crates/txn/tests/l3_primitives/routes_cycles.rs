//! MultiHopRoute and cycle tests (TEST-L3-PRIM-010, 011, 016 plus negatives).

use paralens_txn::l3_structure::{StructuralInvariant, StructuralPrimitiveKind};

use super::common::{
    addr, analyze, assert_edge_to_leaf_invariant, assert_ordered_edges_sorted, evidence, movement,
    primitives_of_kind, token,
};

#[test]
fn test_l3_prim_010_uniswap_v3_style_two_hop_multi_hop_route() {
    let user = addr(0x31);
    let pool_a = addr(0x41);
    let pool_b = addr(0x42);
    let usdc = token(0xB1);
    let weth = token(0xB2);
    let arb = token(0xB3);
    let evidence = evidence(
        0x30,
        vec![
            movement(100, user, pool_a, usdc, 1_000, 0, 1),
            movement(101, pool_a, user, weth, 10, 1, 2),
            movement(102, user, pool_b, weth, 10, 2, 3),
            movement(103, pool_b, user, arb, 500, 3, 4),
        ],
    );
    let (tvfg, l3) = analyze(&evidence);
    assert_edge_to_leaf_invariant(&tvfg, &l3);
    let legs = primitives_of_kind(&l3, StructuralPrimitiveKind::ExchangeLeg);
    assert_eq!(legs.len(), 2);
    assert!(legs.iter().all(|leg| leg.lanes.len() == 2));
    assert_ordered_edges_sorted(&tvfg, &legs);
    let routes = primitives_of_kind(&l3, StructuralPrimitiveKind::TransactionRoute);
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].ordered_edges, vec![0, 1, 2, 3]);
}

#[test]
fn test_l3_prim_011_three_hop_route_four_lanes() {
    let user = addr(0x32);
    let p1 = addr(0x43);
    let p2 = addr(0x44);
    let p3 = addr(0x45);
    let usdc = token(0xC1);
    let weth = token(0xC2);
    let wbtc = token(0xC3);
    let dai = token(0xC4);
    let evidence = evidence(
        0x31,
        vec![
            movement(110, user, p1, usdc, 1_000, 0, 10),
            movement(111, p1, user, weth, 10, 1, 11),
            movement(112, user, p2, weth, 10, 2, 12),
            movement(113, p2, user, wbtc, 1, 3, 13),
            movement(114, user, p3, wbtc, 1, 4, 14),
            movement(115, p3, user, dai, 1_100, 5, 15),
        ],
    );
    let (tvfg, l3) = analyze(&evidence);
    assert_edge_to_leaf_invariant(&tvfg, &l3);
    let legs = primitives_of_kind(&l3, StructuralPrimitiveKind::ExchangeLeg);
    assert_eq!(legs.len(), 3);
    assert!(legs.iter().all(|leg| leg.lanes.len() == 2));
}

#[test]
fn router_conduit_closed_system_decomposes_to_exchange_leg() {
    let user = addr(0x37);
    let input_router = addr(0x50);
    let output_router = addr(0x52);
    let pool = addr(0x51);
    let usdc = token(0xF1);
    let weth = token(0xF2);
    let evidence = evidence(
        0x36,
        vec![
            movement(160, user, input_router, usdc, 1_000, 0, 60),
            movement(161, input_router, pool, usdc, 1_000, 1, 61),
            movement(162, pool, output_router, weth, 10, 2, 62),
            movement(163, output_router, user, weth, 10, 3, 63),
        ],
    );

    let (_, l3) = analyze(&evidence);

    let legs = primitives_of_kind(&l3, StructuralPrimitiveKind::ExchangeLeg);
    let tx_routes = primitives_of_kind(&l3, StructuralPrimitiveKind::TransactionRoute);
    assert!(
        legs.len() == 1 || tx_routes.len() == 1,
        "primitives: {:?}",
        l3.primitives
    );
    let route = legs.first().or_else(|| tx_routes.first()).expect("route");
    assert_eq!(route.actor, Some(user));
    assert_eq!(route.ordered_edges, vec![0, 1, 2, 3]);
    assert_eq!(route.lanes.len(), 2);
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::AmbiguousClosedSystem).len(),
        0
    );
}

#[test]
fn test_l3_prim_016_simple_three_party_profitable_closed_cycle() {
    let arb = addr(0x33);
    let cheap_pool = addr(0x46);
    let expensive_pool = addr(0x47);
    let usdc = token(0xD1);
    let weth = token(0xD2);
    let evidence = evidence(
        0x32,
        vec![
            movement(120, arb, cheap_pool, usdc, 1_000, 0, 20),
            movement(121, cheap_pool, arb, weth, 10, 1, 21),
            movement(122, arb, expensive_pool, weth, 10, 2, 22),
            movement(123, expensive_pool, arb, usdc, 1_050, 3, 23),
        ],
    );
    let (tvfg, l3) = analyze(&evidence);
    assert_edge_to_leaf_invariant(&tvfg, &l3);
    let cycles = primitives_of_kind(&l3, StructuralPrimitiveKind::ProfitableClosedCycle);
    assert_eq!(cycles.len(), 1);
    assert_eq!(cycles[0].actor, Some(arb));
    assert!(cycles[0]
        .invariants
        .contains(&StructuralInvariant::UniqueProfitBeneficiary));
    assert!(cycles[0]
        .invariants
        .contains(&StructuralInvariant::SameLaneProfit));
}

#[test]
fn tiny_closed_cycle_profit_stays_non_profitable_cycle() {
    let arb = addr(0x35);
    let pool_a = addr(0x4A);
    let pool_b = addr(0x4B);
    let usdc = token(0xD6);
    let evidence = evidence(
        0x34,
        vec![
            movement(140, arb, pool_a, usdc, 100, 0, 40),
            movement(141, pool_a, pool_b, usdc, 100, 1, 41),
            movement(142, pool_b, arb, usdc, 101, 2, 42),
        ],
    );

    let (_, l3) = analyze(&evidence);

    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::ProfitableClosedCycle).len(),
        0
    );
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::ClosedCycle).len(),
        0
    );
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::AmbiguousClosedSystem).len(),
        1
    );
}

#[test]
fn two_party_closed_cycle_profit_stays_non_profitable_cycle() {
    let alice = addr(0x36);
    let bob = addr(0x4C);
    let carol = addr(0x4D);
    let usdc = token(0xD7);
    let evidence = evidence(
        0x35,
        vec![
            movement(150, alice, bob, usdc, 100, 0, 50),
            movement(151, bob, alice, usdc, 50, 1, 51),
            movement(152, bob, alice, usdc, 52, 2, 52),
            // Unrelated lane proves participant-count gating is on the candidate cycle, not tx-wide.
            movement(153, carol, bob, token(0xD8), 1, 3, 53),
        ],
    );

    let (_, l3) = analyze(&evidence);

    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::ProfitableClosedCycle).len(),
        0
    );
}

#[test]
fn negative_multi_hop_intermediate_lane_non_zero_becomes_residual() {
    let user = addr(0x34);
    let pool_a = addr(0x48);
    let pool_b = addr(0x49);
    let usdc = token(0xE1);
    let weth = token(0xE2);
    let arb = token(0xE3);
    let evidence = evidence(
        0x33,
        vec![
            movement(130, user, pool_a, usdc, 1_000, 0, 30),
            movement(131, pool_a, user, weth, 10, 1, 31),
            // User keeps 1 WETH, so the intermediate lane is not neutral for the route actor.
            movement(132, user, pool_b, weth, 9, 2, 32),
            movement(133, pool_b, user, arb, 500, 3, 33),
        ],
    );
    let (_, l3) = analyze(&evidence);
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::MultiHopRoute).len(),
        0
    );
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::ExchangeLeg).len(),
        2
    );
}
