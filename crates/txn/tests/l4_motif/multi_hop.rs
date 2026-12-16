use paralens_txn::l3_structure::StructuralPrimitiveKind;
use paralens_txn::l4_meaning::{MotifKind, MotifStatus};

use crate::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn multi_hop_route_becomes_structural_multi_hop_exchange() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let asset_c = lane(3);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 3, asset_b, 200),
        edge_spec(3, 1, asset_c, 300),
    ]);
    let route = primitive(
        0,
        StructuralPrimitiveKind::MultiHopRoute,
        Some(addr(1)),
        vec![0, 1, 2],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![route]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::StructuralMultiHopExchange);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 3);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}

#[test]
fn open_transaction_route_becomes_structural_multi_hop_exchange() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let asset_c = lane(3);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 1, asset_b, 200),
        edge_spec(1, 3, asset_b, 200),
        edge_spec(3, 1, asset_c, 300),
    ]);
    let route = primitive(
        0,
        StructuralPrimitiveKind::TransactionRoute,
        Some(addr(1)),
        vec![0, 1, 2, 3],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![route]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::StructuralMultiHopExchange);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.structural_primitives, vec![0]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 4);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}

#[test]
fn round_trip_transaction_route_becomes_cross_pool_price_convergence() {
    let asset_a = lane(1);
    let asset_b = lane(2);
    let tvfg = tvfg(&[
        edge_spec(1, 2, asset_a, 100),
        edge_spec(2, 1, asset_b, 200),
        edge_spec(1, 3, asset_b, 200),
        edge_spec(3, 1, asset_a, 105),
    ]);
    let route = primitive(
        0,
        StructuralPrimitiveKind::TransactionRoute,
        Some(addr(1)),
        vec![0, 1, 2, 3],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![route]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::CrossPoolPriceConvergence);
    assert_eq!(motif.status, MotifStatus::StructurallyClosed);
    assert_eq!(motif.structural_primitives, vec![0]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 4);
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
