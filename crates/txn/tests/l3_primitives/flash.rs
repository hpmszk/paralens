//! RoundTripEnvelope tests (TEST-L3-PRIM-020..025), all synthetic.

use paralens_txn::l3_structure::{RefusalReason, StructuralInvariant, StructuralPrimitiveKind};
use paralens_txn::reconstruction::AssetId;

use super::common::{
    addr, analyze, assert_edge_to_leaf_invariant, assert_ordered_edges_sorted, evidence, movement,
    primitive_count, primitives_of_kind, residual_with_reason, token,
};

#[test]
fn test_l3_prim_020_balancer_flash_loan_round_trip_plus_profit_flow() {
    let vault = addr(0x10);
    let bot = addr(0x20);
    let pool = addr(0x30);
    let usdc = token(0xA0);
    let weth = token(0xB0);
    let evidence = evidence(
        0x20,
        vec![
            // Synthetic stand-in for 0x7d158375...: USDC borrow, WETH profit, USDC repay.
            movement(1, vault, bot, usdc, 1_000, 0, 5),
            movement(2, pool, bot, weth, 3, 1, 7),
            movement(3, bot, vault, usdc, 1_000, 2, 10),
        ],
    );
    let (tvfg, l3) = analyze(&evidence);
    assert_edge_to_leaf_invariant(&tvfg, &l3);

    let round_trips = primitives_of_kind(&l3, StructuralPrimitiveKind::RoundTripEnvelope);
    assert_eq!(round_trips.len(), 1);
    let rt = round_trips[0];
    assert_eq!(rt.ordered_edges.len(), 2);
    assert_eq!(rt.edge_ids.len(), 2);
    assert_eq!(rt.actor, Some(bot));
    assert!(rt.invariants.contains(&StructuralInvariant::EdgeClosed));
    assert_ordered_edges_sorted(&tvfg, &round_trips);

    let linear = primitives_of_kind(&l3, StructuralPrimitiveKind::LinearFlow);
    assert_eq!(
        linear.len(),
        1,
        "WETH profit extraction remains a linear flow"
    );
}

#[test]
fn test_l3_prim_021_aave_v3_flash_loan_fee_repay_gt_borrow() {
    let aave_pool = addr(0x11);
    let borrower = addr(0x21);
    let dai = token(0xA1);
    let evidence = evidence(
        0x21,
        vec![
            movement(10, aave_pool, borrower, dai, 10_000, 0, 20),
            movement(11, borrower, aave_pool, dai, 10_009, 1, 30),
        ],
    );
    let (tvfg, l3) = analyze(&evidence);
    assert_edge_to_leaf_invariant(&tvfg, &l3);
    let round_trips = primitives_of_kind(&l3, StructuralPrimitiveKind::RoundTripEnvelope);
    assert_eq!(round_trips.len(), 1);
    assert_eq!(round_trips[0].actor, Some(borrower));
}

#[test]
fn test_l3_prim_022_uniswap_v3_flash_call_round_trip() {
    let uni_pool = addr(0x12);
    let borrower = addr(0x22);
    let usdc = token(0xA2);
    let evidence = evidence(
        0x22,
        vec![
            movement(20, uni_pool, borrower, usdc, 500, 0, 40),
            movement(21, borrower, uni_pool, usdc, 501, 1, 41),
        ],
    );
    let (_, l3) = analyze(&evidence);
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::RoundTripEnvelope).len(),
        1
    );
}

#[test]
fn test_l3_prim_023_nested_flash_loans_detect_two_envelopes() {
    let outer_provider = addr(0x13);
    let inner_provider = addr(0x14);
    let bot = addr(0x23);
    let dai = token(0xA3);
    let usdc = token(0xA4);
    let evidence = evidence(
        0x23,
        vec![
            movement(30, outer_provider, bot, dai, 1_000, 0, 50),
            movement(31, inner_provider, bot, usdc, 2_000, 1, 60),
            movement(32, bot, inner_provider, usdc, 2_000, 2, 70),
            movement(33, bot, outer_provider, dai, 1_000, 3, 80),
        ],
    );
    let (tvfg, l3) = analyze(&evidence);
    assert_edge_to_leaf_invariant(&tvfg, &l3);
    let round_trips = primitives_of_kind(&l3, StructuralPrimitiveKind::RoundTripEnvelope);
    assert_eq!(round_trips.len(), 2);
    assert!(round_trips[0]
        .edge_ids
        .is_disjoint(&round_trips[1].edge_ids));
    assert_ordered_edges_sorted(&tvfg, &round_trips);
}

#[test]
fn test_l3_prim_024_zero_fee_flash_repay_equals_borrow() {
    let provider = addr(0x15);
    let borrower = addr(0x25);
    let usdc = token(0xA5);
    let evidence = evidence(
        0x24,
        vec![
            movement(40, provider, borrower, usdc, 777, 0, 90),
            movement(41, borrower, provider, usdc, 777, 1, 91),
        ],
    );
    let (_, l3) = analyze(&evidence);
    assert_eq!(
        primitives_of_kind(&l3, StructuralPrimitiveKind::RoundTripEnvelope).len(),
        1
    );
}

#[test]
fn test_l3_prim_025_under_repaid_flash_refuses_residual() {
    let provider = addr(0x16);
    let borrower = addr(0x26);
    let usdc = token(0xA6);
    let evidence = evidence(
        0x25,
        vec![
            movement(50, provider, borrower, usdc, 1_000, 0, 100),
            movement(51, borrower, provider, usdc, 999, 1, 101),
        ],
    );
    let (_, l3) = analyze(&evidence);
    assert_eq!(
        primitive_count(&l3, StructuralPrimitiveKind::RoundTripEnvelope),
        0
    );
    assert!(residual_with_reason(&l3, RefusalReason::EdgeClosureFailed));
}

#[test]
fn test_l3_prim_004_fee_on_transfer_structural_net_edge_is_linear() {
    let sender = addr(0x17);
    let receiver = addr(0x27);
    let fot = AssetId::Erc20(addr(0xA7));
    let evidence = evidence(0x04, vec![movement(60, sender, receiver, fot, 95, 0, 110)]);
    let (_, l3) = analyze(&evidence);
    let linear = primitives_of_kind(&l3, StructuralPrimitiveKind::LinearFlow);
    assert_eq!(linear.len(), 1);
    assert_eq!(linear[0].actor, Some(sender));
}
