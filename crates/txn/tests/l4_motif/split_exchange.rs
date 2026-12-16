use paralens_txn::l3_structure::StructuralPrimitiveKind;
use paralens_txn::l4_meaning::{MotifKind, MotifStatus};

use crate::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn compatible_exchange_legs_become_structural_split_exchange() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 1, asset_b, 110),
        edge_spec(1, 3, asset_a, 50),
        edge_spec(3, 1, asset_b, 55),
    ]);
    let leg_one = primitive(
        0,
        StructuralPrimitiveKind::ExchangeLeg,
        Some(addr(1)),
        vec![0, 1],
        &tvfg,
    );
    let leg_two = primitive(
        1,
        StructuralPrimitiveKind::ExchangeLeg,
        Some(addr(1)),
        vec![2, 3],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![leg_one, leg_two]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::StructuralSplitExchange);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.structural_primitives, vec![0, 1]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 4);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
