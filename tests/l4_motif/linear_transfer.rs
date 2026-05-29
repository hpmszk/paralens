use paralens::l3_structure::StructuralPrimitiveKind;
use paralens::l4_meaning::{MotifKind, MotifStatus};

use crate::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn single_linear_flow_becomes_linear_transfer() {
    let asset = lane(1);
    let tvfg = tvfg(&[edge_spec(1, 2, asset, 100)]);
    let primitive = primitive(
        0,
        StructuralPrimitiveKind::LinearFlow,
        Some(addr(1)),
        vec![0],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![primitive]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::LinearTransfer);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.actor, Some(addr(1)));
    assert_eq!(motif.input_edges, vec![0]);
    assert_eq!(l4.edge_coverage[&0].exclusive.get(&0), Some(&motif.id));
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}

#[test]
fn ambiguous_closed_system_edges_become_individual_linear_transfers() {
    let asset = lane(1);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset, 100),
        edge_spec(2, 3, asset, 100),
        edge_spec(3, 1, asset, 100),
    ]);
    let primitive = primitive(
        0,
        StructuralPrimitiveKind::AmbiguousClosedSystem,
        Some(addr(1)),
        vec![0, 1, 2],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![primitive]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 3);
    assert!(l4
        .motifs
        .iter()
        .all(|motif| motif.kind == MotifKind::LinearTransfer));
    assert_eq!(
        l4.motifs
            .iter()
            .map(|motif| motif.input_edges.clone())
            .collect::<Vec<_>>(),
        vec![vec![0], vec![1], vec![2]]
    );
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 3);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
