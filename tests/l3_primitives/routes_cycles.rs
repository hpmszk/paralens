//! MultiHopRoute and cycle tests (TEST-L3-PRIM-010, 011, 016 plus negatives).

use paralens::l3_structure::{RefusalReason, StructuralInvariant, StructuralPrimitiveKind};

use super::common::{
    addr, analyze, assert_edge_to_leaf_invariant, assert_ordered_edges_sorted, evidence, movement,
    primitives_of_kind, residual_with_reason, token,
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
    let routes = primitives_of_kind(&l3, StructuralPrimitiveKind::MultiHopRoute);
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].lanes.len(), 3);
    assert!(routes[0]
        .invariants
        .contains(&StructuralInvariant::IntermediateLaneNeutrality));
    assert_ordered_edges_sorted(&tvfg, &routes);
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
    let routes = primitives_of_kind(&l3, StructuralPrimitiveKind::MultiHopRoute);
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].lanes.len(), 4);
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
    assert!(residual_with_reason(&l3, RefusalReason::EdgeClosureFailed));
}
