//! Structural round-trip envelope detector.

use crate::l3_structure::{FlowScope, RefusalReason, StructuralPrimitiveKind};
use crate::l4_meaning::detector::{
    edges_available, has_origin_uncertain, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::detectors::{
    classify_actor_edges, counterparties_for_primitive, primitives_in_scope,
};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
    ResidualReason,
};

/// Converts L3 `RoundTripEnvelope` primitives into structural round-trip motifs.
pub struct StructuralRoundTripDetector;

impl Detector for StructuralRoundTripDetector {
    fn id(&self) -> DetectorId {
        6
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::RoundTripEnvelope,
        )
        .any(|primitive| edges_available(&primitive.edge_ids, ctx))
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        let mut motifs = Vec::new();
        let mut coverage_claims = Vec::new();
        let mut next_id = ctx.motif_id_base;

        for primitive in primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::RoundTripEnvelope,
        ) {
            if !edges_available(&primitive.edge_ids, ctx) {
                continue;
            }

            if has_origin_uncertain(ctx.tvfg, &primitive.edge_ids) {
                motifs.push(refused_motif(scope, ctx, self, next_id, primitive));
                coverage_claims.extend(primitive.ordered_edges.iter().map(|edge_id| {
                    CoverageClaim {
                        edge_id: *edge_id,
                        kind: CoverageClaimKind::Residual {
                            reason: ResidualReason::OriginUncertainExcluded,
                        },
                        motif_id: next_id,
                    }
                }));
                next_id = next_id.saturating_add(1);
                continue;
            }

            let (input_edges, output_edges) = classify_actor_edges(ctx.tvfg, primitive);
            motifs.push(Motif {
                id: next_id,
                kind: MotifKind::StructuralRoundTrip,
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
            coverage_claims.extend(primitive.ordered_edges.iter().map(|edge_id| CoverageClaim {
                edge_id: *edge_id,
                kind: CoverageClaimKind::Exclusive,
                motif_id: next_id,
            }));
            next_id = next_id.saturating_add(1);
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}

fn refused_motif(
    scope: &FlowScope,
    ctx: &DetectorCtx<'_>,
    detector: &StructuralRoundTripDetector,
    id: u32,
    primitive: &crate::l3_structure::StructuralPrimitive,
) -> Motif {
    Motif {
        id,
        kind: MotifKind::StructuralRoundTrip,
        status: MotifStatus::Refused,
        confidence: ClaimConfidence::High,
        scope_id: scope.id,
        actor: primitive.actor,
        counterparties: counterparties_for_primitive(ctx.tvfg, primitive),
        input_edges: Vec::new(),
        output_edges: Vec::new(),
        fee_edges: Vec::new(),
        envelope_shared_edges: Vec::new(),
        residual_edges: primitive.ordered_edges.clone(),
        non_value_events: Vec::new(),
        structural_primitives: vec![primitive.id],
        registry_evidence: Vec::new(),
        evidence: primitive.evidence.clone(),
        provenance: provenance(ctx, detector),
        refusal_reasons: vec![RefusalReason::OriginUncertain],
    }
}
