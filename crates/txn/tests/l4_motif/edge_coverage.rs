use std::collections::BTreeSet;

use paralens_txn::l3_structure::StructuralPrimitiveKind;
use paralens_txn::l4_meaning::detector::{run_detectors, Detector, DetectorCtx, DetectorOutput};
use paralens_txn::l4_meaning::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind,
    MotifProvenance, MotifStatus, ResidualReason,
};

use crate::common::{build, edge_spec, l3, lane, primitive, tvfg, NoopResolver};

#[test]
fn uncovered_edges_become_unknown_but_traced_residuals() {
    let tvfg = tvfg(&[edge_spec(1, 2, lane(1), 100)]);
    let l3 = l3(&tvfg, Vec::new());
    let l4 = build(&tvfg, &l3);

    assert_eq!(
        l4.edge_coverage[&0].typed_residual.get(&0),
        Some(&ResidualReason::UnknownButTraced)
    );
    assert!(l4.edge_coverage[&0].unclassified.is_empty());
}

#[test]
fn envelope_shared_claim_wins_over_exclusive_coverage() {
    let tvfg = tvfg(&[edge_spec(1, 2, lane(1), 100)]);
    let linear = primitive(
        0,
        StructuralPrimitiveKind::LinearFlow,
        Some(crate::common::addr(1)),
        vec![0],
        &tvfg,
    );
    let l3 = l3(&tvfg, vec![linear]);
    let detectors: Vec<Box<dyn Detector>> = vec![Box::new(SharedClaimDetector)];
    let (motifs, coverage) = run_detectors(
        &tvfg,
        &l3.scopes,
        &l3.primitives,
        &l3.non_value_events,
        &[],
        &[],
        &NoopResolver,
        1,
        100,
        &l3.quality,
        &"test".to_string(),
        false,
        &detectors,
    );

    assert_eq!(motifs.len(), 2);
    assert!(coverage[&0].exclusive.is_empty());
    assert_eq!(coverage[&0].envelope_shared[&0], BTreeSet::from([0, 1]));
    assert!(coverage[&0].unclassified.is_empty());
}

struct SharedClaimDetector;

impl Detector for SharedClaimDetector {
    fn id(&self) -> DetectorId {
        99
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(
        &self,
        _scope: &paralens_txn::l3_structure::FlowScope,
        _ctx: &DetectorCtx<'_>,
    ) -> bool {
        true
    }

    fn detect(
        &self,
        scope: &paralens_txn::l3_structure::FlowScope,
        ctx: &DetectorCtx<'_>,
    ) -> DetectorOutput {
        let parent_id = ctx.motif_id_base;
        let child_id = parent_id + 1;
        DetectorOutput {
            motifs: vec![
                motif(scope.id, parent_id, MotifKind::StructuralRoundTrip),
                motif(scope.id, child_id, MotifKind::LinearTransfer),
            ],
            coverage_claims: vec![
                CoverageClaim {
                    edge_id: 0,
                    kind: CoverageClaimKind::Exclusive,
                    motif_id: child_id,
                },
                CoverageClaim {
                    edge_id: 0,
                    kind: CoverageClaimKind::EnvelopeShared {
                        parent_motif_id: parent_id,
                    },
                    motif_id: child_id,
                },
            ],
        }
    }
}

fn motif(scope_id: u32, id: u32, kind: MotifKind) -> Motif {
    Motif {
        id,
        kind,
        status: MotifStatus::StructurallyClosed,
        confidence: ClaimConfidence::High,
        scope_id,
        actor: None,
        counterparties: Vec::new(),
        input_edges: Vec::new(),
        output_edges: Vec::new(),
        fee_edges: Vec::new(),
        envelope_shared_edges: Vec::new(),
        residual_edges: Vec::new(),
        non_value_events: Vec::new(),
        structural_primitives: Vec::new(),
        registry_evidence: Vec::new(),
        evidence: Vec::new(),
        provenance: MotifProvenance {
            registry_snapshot_id: "test".to_string(),
            detector_version: 1,
            detector_id: 99,
        },
        refusal_reasons: Vec::new(),
        mechanism: false,
    }
}
