//! Cross-scope ambiguous closed system merge (aggregator conduit splits).

use paralens_txn::l3_structure::StructuralPrimitiveKind;

use super::common::{addr, analyze, evidence, movement, primitives_of_kind, token};

#[test]
fn split_asset_scopes_merge_to_exchange_leg() {
    let user = addr(0x38);
    let executor = addr(0x51);
    let pool = addr(0x52);
    let usdc = token(0xE1);
    let weth = token(0xE2);
    let evidence = evidence(
        0x37,
        vec![
            movement(170, user, executor, usdc, 1_000, 0, 60),
            movement(171, executor, pool, usdc, 1_000, 1, 60),
            movement(172, executor, pool, usdc, 500, 2, 60),
            movement(173, pool, executor, weth, 10, 3, 80),
            movement(174, executor, user, weth, 10, 4, 80),
        ],
    );

    let (_, l3) = analyze(&evidence);

    let summary: Vec<_> = l3
        .primitives
        .iter()
        .map(|p| format!("{:?} scope={} edges={:?}", p.kind, p.scope_id, p.edge_ids))
        .collect();
    let ambiguous = primitives_of_kind(&l3, StructuralPrimitiveKind::AmbiguousClosedSystem);
    let legs = primitives_of_kind(&l3, StructuralPrimitiveKind::ExchangeLeg);
    assert!(
        !legs.is_empty() && ambiguous.is_empty(),
        "primitives: {summary:?}"
    );
}
