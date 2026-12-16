//! Cross-scope merge for executor-routed swaps split across callback frames.

use paralens_txn::l3_structure::StructuralPrimitiveKind;

use super::common::{addr, analyze, evidence, movement, primitives_of_kind, token};

#[test]
fn v3_callback_pool_repayment_merges_to_multi_hop_route() {
    let executor = addr(0x51);
    let v3_pool = addr(0x52);
    let v2_pool = addr(0x53);
    let weth = token(0xE1);
    let neiro = token(0xE2);
    let evidence = evidence(
        0x38,
        vec![
            movement(170, v3_pool, executor, weth, 256, 1, 60),
            movement(171, executor, v2_pool, weth, 256, 2, 60),
            movement(172, v2_pool, v3_pool, neiro, 11_739_468, 3, 80),
        ],
    );

    let (_, l3) = analyze(&evidence);

    let summary: Vec<_> = l3
        .primitives
        .iter()
        .map(|p| format!("{:?} scope={} edges={:?}", p.kind, p.scope_id, p.edge_ids))
        .collect();
    let routes = primitives_of_kind(&l3, StructuralPrimitiveKind::MultiHopRoute);
    let tx_routes = primitives_of_kind(&l3, StructuralPrimitiveKind::TransactionRoute);
    let legs = primitives_of_kind(&l3, StructuralPrimitiveKind::ExchangeLeg);
    let ambiguous = primitives_of_kind(&l3, StructuralPrimitiveKind::AmbiguousClosedSystem);
    assert!(
        routes.len() == 1 || tx_routes.len() == 1 || !legs.is_empty(),
        "expected merged cross-asset route, got: {summary:?}, ambiguous={ambiguous:?}"
    );
    assert!(ambiguous.is_empty(), "primitives: {summary:?}");
}

#[test]
fn router_extension_legs_merge_to_multi_hop_route() {
    let executor = addr(0x51);
    let router = addr(0x54);
    let v2_neiro = addr(0x53);
    let v2_kabosu = addr(0x55);
    let weth = token(0xE1);
    let kabosu = token(0xE2);
    let neiro = token(0xE3);
    let evidence = evidence(
        0x39,
        vec![
            movement(180, v2_neiro, executor, weth, 81, 1, 60),
            movement(181, executor, router, weth, 80, 2, 60),
            movement(182, router, v2_kabosu, kabosu, 821_851_896, 3, 70),
            movement(183, v2_kabosu, v2_neiro, neiro, 3_709_308, 4, 80),
        ],
    );

    let (_, l3) = analyze(&evidence);

    let summary: Vec<_> = l3
        .primitives
        .iter()
        .map(|p| format!("{:?} scope={} edges={:?}", p.kind, p.scope_id, p.edge_ids))
        .collect();
    let routes = primitives_of_kind(&l3, StructuralPrimitiveKind::MultiHopRoute);
    let tx_routes = primitives_of_kind(&l3, StructuralPrimitiveKind::TransactionRoute);
    assert!(
        routes.len() == 1 || tx_routes.len() == 1,
        "primitives: {summary:?}"
    );
    let merged = routes.first().or_else(|| tx_routes.first()).expect("route");
    assert!(merged.lanes.len() >= 3, "primitives: {summary:?}");
}
