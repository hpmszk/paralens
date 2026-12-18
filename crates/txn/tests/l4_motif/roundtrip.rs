use paralens_txn::l3_structure::StructuralPrimitiveKind;
use paralens_txn::l4_meaning::{MotifKind, MotifStatus, ResidualReason};

use crate::common::{addr, build, edge_spec, l3, lane, primitive, tvfg};

#[test]
fn round_trip_envelope_becomes_structural_round_trip() {
    let asset = lane(1);
    let profit_asset = lane(2);
    let tvfg = tvfg(&[
        edge_spec(2, 1, asset, 100),
        edge_spec(1, 3, profit_asset, 10),
        edge_spec(1, 2, asset, 101),
    ]);
    let envelope = primitive(
        0,
        StructuralPrimitiveKind::RoundTripEnvelope,
        Some(addr(1)),
        vec![0, 2],
        &tvfg,
    );
    let inner = primitive(
        1,
        StructuralPrimitiveKind::LinearFlow,
        Some(addr(1)),
        vec![1],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![envelope, inner]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 2);
    let roundtrip = l4
        .motifs
        .iter()
        .find(|motif| motif.kind == MotifKind::StructuralRoundTrip)
        .expect("roundtrip motif exists");
    assert_eq!(roundtrip.status, MotifStatus::StructurallyClosed);
    assert_eq!(roundtrip.input_edges, vec![0]);
    assert_eq!(roundtrip.output_edges, vec![2]);
    assert_eq!(roundtrip.envelope_shared_edges, vec![0, 2]);
    assert_eq!(l4.edge_coverage[&0].exclusive.len(), 1);
    assert_eq!(l4.edge_coverage[&0].envelope_shared.len(), 2);
    assert!(!l4.edge_coverage[&0]
        .typed_residual
        .values()
        .any(|reason| *reason == ResidualReason::UnknownButTraced));
}
