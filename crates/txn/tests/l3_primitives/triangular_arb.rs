//! Triangular arb legs split across callback frames (same layout as router extension).

use paralens_txn::l3_structure::StructuralPrimitiveKind;

use super::common::{addr, analyze, evidence, movement, primitives_of_kind, token};

#[test]
fn triangular_arb_legs_merge_to_multi_hop_or_cycle() {
    let executor = addr(0x51);
    let router = addr(0x54);
    let v2_elon = addr(0x52);
    let v2_neiro = addr(0x53);
    let elon = token(0xE1);
    let weth = token(0xE2);
    let neiro = token(0xE3);
    let evidence = evidence(
        0x3A,
        vec![
            movement(190, v2_elon, executor, elon, 29_156_386, 1, 60),
            movement(191, executor, router, elon, 29_000_000, 2, 60),
            movement(192, router, v2_neiro, weth, 1_446, 3, 70),
            movement(193, v2_neiro, executor, neiro, 57_265, 4, 80),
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
    let cycles = primitives_of_kind(&l3, StructuralPrimitiveKind::ProfitableClosedCycle);
    let ambiguous = primitives_of_kind(&l3, StructuralPrimitiveKind::AmbiguousClosedSystem);
    assert!(
        routes.len() == 1 || tx_routes.len() == 1 || cycles.len() == 1,
        "expected merged route or cycle, got: {summary:?}, ambiguous={ambiguous:?}"
    );
    assert!(ambiguous.is_empty(), "primitives: {summary:?}");
}
