use paralens_txn::l3_structure::StructuralPrimitiveKind;
use paralens_txn::l4_meaning::{MotifKind, MotifStatus};

use crate::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn exchange_leg_becomes_structural_exchange() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let tvfg = tvfg(&[edge_spec(1, 2, asset_a, 100), edge_spec(2, 1, asset_b, 200)]);
    let primitive = primitive(
        0,
        StructuralPrimitiveKind::ExchangeLeg,
        Some(addr(1)),
        vec![0, 1],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![primitive]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::StructuralExchange);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.input_edges, vec![0]);
    assert_eq!(motif.output_edges, vec![1]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 2);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
