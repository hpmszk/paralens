use paralens_txn::l3_structure::{RefusalReason, StructuralPrimitiveKind};
use paralens_txn::l4_meaning::{MotifKind, MotifStatus, ResidualReason};

use crate::common::{addr, build, l3, lane, primitive, tvfg, uncertain_edge_spec};

#[test]
fn required_origin_uncertain_edges_refuse_roundtrip_detector() {
    let asset = lane(1);
    let tvfg = tvfg(&[
        uncertain_edge_spec(2, 1, asset, 100),
        uncertain_edge_spec(1, 2, asset, 101),
    ]);
    let envelope = primitive(
        0,
        StructuralPrimitiveKind::RoundTripEnvelope,
        Some(addr(1)),
        vec![0, 1],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![envelope]);
    let l4 = build(&tvfg, &l3);

    assert_eq!(l4.motifs.len(), 1);
    let motif = &l4.motifs[0];
    assert_eq!(motif.kind, MotifKind::StructuralRoundTrip);
    assert_eq!(motif.status, MotifStatus::Refused);
    assert_eq!(motif.refusal_reasons, vec![RefusalReason::OriginUncertain]);
    assert_eq!(
        l4.edge_coverage[&0].typed_residual.get(&0),
        Some(&ResidualReason::OriginUncertainExcluded)
    );
    assert_eq!(
        l4.edge_coverage[&0].typed_residual.get(&1),
        Some(&ResidualReason::OriginUncertainExcluded)
    );
    assert!(l4.edge_coverage[&0].exclusive.is_empty());
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}
