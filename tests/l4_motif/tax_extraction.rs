use paralens::l3_structure::StructuralPrimitiveKind;
use paralens::l4_meaning::{MotifKind, MotifStatus};

use super::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn fee_redirect_primitive_emits_tax_extraction() {
    let token = lane(1);
    let weth = lane(2);
    let tvfg = tvfg(&[
        edge_spec(1, 2, token, 100),
        edge_spec(2, 3, token, 100),
        edge_spec(3, 2, weth, 5),
        edge_spec(2, 4, weth, 5),
    ]);
    let structure = l3(
        &tvfg,
        vec![primitive(
            0,
            StructuralPrimitiveKind::FeeRedirect,
            Some(addr(1)),
            vec![0, 1, 2, 3],
            &tvfg,
        )],
    );

    let meaning = build(&tvfg, &structure);

    let tax = meaning
        .motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::TaxExtraction)
        .expect("tax extraction motif");
    assert_eq!(tax.status, MotifStatus::StructurallyClosed);
    assert_eq!(tax.actor, Some(addr(1)));
    assert_eq!(tax.structural_primitives, vec![0]);
    assert!(meaning
        .motifs
        .iter()
        .all(|motif| motif.kind != MotifKind::CyclicArbitrage));
}
