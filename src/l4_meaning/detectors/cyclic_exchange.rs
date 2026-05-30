//! Cyclic exchange structural detector.

use crate::l3_structure::{FlowScope, StructuralPrimitiveKind};
use crate::l4_meaning::detector::{
    edges_available, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::detectors::{
    classify_actor_edges, counterparties_for_primitive, primitives_in_scope,
};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
};

/// Converts closed, non-profit-proven L3 systems into `CyclicExchange` motifs.
pub struct CyclicExchangeDetector;

impl Detector for CyclicExchangeDetector {
    fn id(&self) -> DetectorId {
        3
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        [
            StructuralPrimitiveKind::ClosedCycle,
            StructuralPrimitiveKind::AmbiguousClosedSystem,
        ]
        .into_iter()
        .any(|kind| {
            primitives_in_scope(ctx.primitives, scope.id, kind)
                .any(|primitive| edges_available(&primitive.edge_ids, ctx))
        })
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        let mut motifs = Vec::new();
        let mut coverage_claims = Vec::new();
        let mut next_id = ctx.motif_id_base;

        for kind in [
            StructuralPrimitiveKind::ClosedCycle,
            StructuralPrimitiveKind::AmbiguousClosedSystem,
        ] {
            for primitive in primitives_in_scope(ctx.primitives, scope.id, kind) {
                if !edges_available(&primitive.edge_ids, ctx) {
                    continue;
                }
                let (input_edges, output_edges) = classify_actor_edges(ctx.tvfg, primitive);
                motifs.push(Motif {
                    id: next_id,
                    kind: MotifKind::CyclicExchange,
                    status: MotifStatus::StructurallyClosed,
                    confidence: ClaimConfidence::High,
                    scope_id: scope.id,
                    actor: primitive.actor,
                    counterparties: counterparties_for_primitive(ctx.tvfg, primitive),
                    input_edges,
                    output_edges,
                    fee_edges: Vec::new(),
                    envelope_shared_edges: Vec::new(),
                    residual_edges: Vec::new(),
                    non_value_events: Vec::new(),
                    structural_primitives: vec![primitive.id],
                    registry_evidence: Vec::new(),
                    evidence: primitive.evidence.clone(),
                    provenance: provenance(ctx, self),
                    refusal_reasons: Vec::new(),
                });
                coverage_claims.extend(primitive.ordered_edges.iter().map(|edge_id| {
                    CoverageClaim {
                        edge_id: *edge_id,
                        kind: CoverageClaimKind::Exclusive,
                        motif_id: next_id,
                    }
                }));
                next_id = next_id.saturating_add(1);
            }
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}
