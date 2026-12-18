use paralens_txn::l3_structure::StructuralPrimitiveKind;
use paralens_txn::l4_meaning::{MotifKind, MotifStatus};

use crate::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn profitable_closed_cycle_becomes_cyclic_arbitrage() {
    let asset_a = lane(1);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 3, asset_a, 100),
        edge_spec(3, 1, asset_a, 110),
    ]);
    let cycle = primitive(
        0,
        StructuralPrimitiveKind::ProfitableClosedCycle,
        None,
        vec![0, 1, 2],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![cycle]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::CyclicArbitrage);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.actor, Some(addr(1)));
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 3);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}

#[test]
fn closed_cycle_becomes_cyclic_exchange() {
    let asset_a = lane(1);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 3, asset_a, 100),
        edge_spec(3, 1, asset_a, 100),
    ]);
    let cycle = primitive(
        0,
        StructuralPrimitiveKind::ClosedCycle,
        Some(addr(1)),
        vec![0, 1, 2],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![cycle]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::CyclicExchange);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.structural_primitives, vec![0]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 3);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}

#[test]
fn ambiguous_closed_system_becomes_closed_value_flow() {
    let asset_a = lane(1);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 3, asset_a, 100),
        edge_spec(3, 1, asset_a, 100),
    ]);
    let cycle = primitive(
        0,
        StructuralPrimitiveKind::AmbiguousClosedSystem,
        Some(addr(1)),
        vec![0, 1, 2],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![cycle]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::ClosedValueFlow);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.structural_primitives, vec![0]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 3);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
