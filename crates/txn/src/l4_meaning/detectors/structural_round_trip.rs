//! Structural round-trip envelope detector.

use crate::l3_structure::{FlowScope, RefusalReason, StructuralPrimitiveKind};
use crate::l4_meaning::detector::{
    edges_available, has_origin_uncertain, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::detectors::{counterparties_for_primitive, primitives_in_scope};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
    ResidualReason,
};
use crate::registry::{EventSemantic, RegistryConfidence};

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

            let Some((borrow_edge, repay_edge)) = round_trip_boundary_edges(primitive) else {
                continue;
            };
            let registry_evidence = flash_loan_registry_evidence(ctx, borrow_edge);
            let (kind, status) = if registry_evidence.is_empty() {
                (
                    MotifKind::StructuralRoundTrip,
                    MotifStatus::StructurallyClosed,
                )
            } else {
                (MotifKind::FlashLoan, MotifStatus::Proven)
            };
            motifs.push(Motif {
                id: next_id,
                kind,
                status,
                confidence: ClaimConfidence::High,
                scope_id: scope.id,
                actor: primitive.actor,
                counterparties: counterparties_for_primitive(ctx.tvfg, primitive),
                input_edges: vec![borrow_edge],
                output_edges: vec![repay_edge],
                fee_edges: Vec::new(),
                envelope_shared_edges: vec![borrow_edge, repay_edge],
                residual_edges: Vec::new(),
                non_value_events: Vec::new(),
                structural_primitives: vec![primitive.id],
                registry_evidence,
                evidence: primitive.evidence.clone(),
                provenance: provenance(ctx, self),
                refusal_reasons: Vec::new(),
                mechanism: false,
            });
            coverage_claims.extend([borrow_edge, repay_edge].into_iter().map(|edge_id| {
                CoverageClaim {
                    edge_id,
                    kind: CoverageClaimKind::EnvelopeShared {
                        parent_motif_id: next_id,
                    },
                    motif_id: next_id,
                }
            }));
            next_id = next_id.saturating_add(1);
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}

fn round_trip_boundary_edges(
    primitive: &crate::l3_structure::StructuralPrimitive,
) -> Option<(
    crate::l2_ledger::tvfg::EdgeId,
    crate::l2_ledger::tvfg::EdgeId,
)> {
    Some((
        *primitive.ordered_edges.first()?,
        *primitive.ordered_edges.last()?,
    ))
}

fn flash_loan_registry_evidence(
    ctx: &DetectorCtx<'_>,
    borrow_edge_id: crate::l2_ledger::tvfg::EdgeId,
) -> Vec<crate::registry::RegistryEvidenceRef> {
    let Some(borrow_edge) = ctx.tvfg.edges.get(borrow_edge_id as usize) else {
        return Vec::new();
    };
    let Some(provider) = ctx
        .tvfg
        .nodes
        .get(&borrow_edge.from)
        .map(|node| node.address)
    else {
        return Vec::new();
    };

    let mut evidence = Vec::new();
    for log in ctx.logs.iter().filter(|log| log.address == provider) {
        evidence.extend(
            ctx.registry_resolver
                .resolve_event(ctx.chain_id, log, ctx.block_number)
                .into_iter()
                .filter(|reference| {
                    ctx.registry_resolver.event_semantic(reference)
                        == Some(EventSemantic::FlashLoan)
                        && reference.confidence == RegistryConfidence::High
                }),
        );
    }
    for frame in ctx.frames.iter().filter(|frame| frame.to == Some(provider)) {
        evidence.extend(
            ctx.registry_resolver
                .resolve_selector(ctx.chain_id, frame, ctx.block_number)
                .into_iter()
                .filter(|reference| {
                    ctx.registry_resolver.selector_semantic(reference)
                        == Some(crate::registry::SelectorSemantic::FlashLoan)
                        && matches!(
                            reference.confidence,
                            RegistryConfidence::High | RegistryConfidence::Medium
                        )
                }),
        );
    }
    evidence.sort();
    evidence.dedup();
    evidence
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
        mechanism: false,
    }
}
