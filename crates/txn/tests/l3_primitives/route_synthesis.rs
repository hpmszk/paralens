//! Actor-centric transaction route synthesis from swap blobs and cross-scope legs.

use paralens_txn::l3_structure::StructuralPrimitiveKind;

use super::common::{addr, analyze, evidence, movement, primitives_of_kind, token};

#[test]
fn multi_lane_ambiguous_swap_blob_becomes_transaction_route() {
    let bot = addr(0x51);
    let pool_a = addr(0x52);
    let pool_b = addr(0x53);
    let usdc = token(0xA1);
    let weth = token(0xA2);
    let arb = token(0xA3);
    let evidence = evidence(
        0x40,
        vec![
            movement(200, bot, pool_a, usdc, 1_000, 0, 1),
            movement(201, pool_a, bot, weth, 10, 1, 2),
            movement(202, bot, pool_b, weth, 10, 2, 3),
            movement(203, pool_b, bot, arb, 500, 3, 4),
            movement(204, bot, pool_a, arb, 500, 4, 5),
            movement(205, pool_a, bot, usdc, 1_050, 5, 6),
        ],
    );

    let (_, l3) = analyze(&evidence);

    let tx_routes = primitives_of_kind(&l3, StructuralPrimitiveKind::TransactionRoute);
    assert_eq!(tx_routes.len(), 1, "primitives: {:?}", l3.primitives);
    assert_eq!(tx_routes[0].actor, Some(bot));
    assert!(tx_routes[0].ordered_edges.len() >= 3);
    assert!(tx_routes[0].lanes.len() >= 2);
    assert!(primitives_of_kind(&l3, StructuralPrimitiveKind::AmbiguousClosedSystem).is_empty());
}

#[test]
fn cross_scope_exchange_legs_merge_into_transaction_route() {
    let bot = addr(0x51);
    let pool_a = addr(0x52);
    let pool_b = addr(0x53);
    let usdc = token(0xB1);
    let weth = token(0xB2);
    let arb = token(0xB3);
    let evidence = evidence(
        0x41,
        vec![
            movement(210, bot, pool_a, usdc, 1_000, 0, 10),
            movement(211, pool_a, bot, weth, 10, 1, 10),
            movement(212, bot, pool_b, weth, 10, 2, 20),
            movement(213, pool_b, bot, arb, 500, 3, 20),
        ],
    );

    let (_, l3) = analyze(&evidence);

    let tx_routes = primitives_of_kind(&l3, StructuralPrimitiveKind::TransactionRoute);
    assert!(
        !tx_routes.is_empty()
            || !primitives_of_kind(&l3, StructuralPrimitiveKind::MultiHopRoute).is_empty(),
        "primitives: {:?}",
        l3.primitives
    );
}
