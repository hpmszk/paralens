//! Linear transfer structural detector.

use crate::l3_structure::{FlowScope, StructuralPrimitiveKind};
use crate::l4_meaning::detector::{
    edges_available, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::detectors::{counterparties_for_primitive, primitives_in_scope};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
};

/// Converts L3 transfer-like primitives into `LinearTransfer` motifs.
pub struct LinearTransferDetector;

impl Detector for LinearTransferDetector {
    fn id(&self) -> DetectorId {
        7
    }

    fn version(&self) -> u32 {
        2
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::LinearFlow,
        )
        .any(|primitive| edges_available(&primitive.edge_ids, ctx))
            || primitives_in_scope(
                ctx.primitives,
                scope.id,
                StructuralPrimitiveKind::AmbiguousClosedSystem,
            )
            .any(|primitive| {
                primitive
                    .ordered_edges
                    .iter()
                    .any(|edge_id| !ctx.claimed_exclusive_edges.contains(edge_id))
            })
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        let mut motifs = Vec::new();
        let mut coverage_claims = Vec::new();
        let mut next_id = ctx.motif_id_base;

        for primitive in primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::LinearFlow,
        ) {
            if !edges_available(&primitive.edge_ids, ctx) {
                continue;
            }
            let input_edges = primitive.ordered_edges.clone();
            motifs.push(Motif {
                id: next_id,
                kind: MotifKind::LinearTransfer,
                status: MotifStatus::StructurallyClosed,
                confidence: ClaimConfidence::High,
                scope_id: scope.id,
                actor: primitive.actor,
                counterparties: counterparties_for_primitive(ctx.tvfg, primitive),
                input_edges: input_edges.clone(),
                output_edges: Vec::new(),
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
            coverage_claims.extend(input_edges.iter().map(|edge_id| CoverageClaim {
                edge_id: *edge_id,
                kind: CoverageClaimKind::Exclusive,
                motif_id: next_id,
            }));
            next_id = next_id.saturating_add(1);
        }

        for primitive in primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::AmbiguousClosedSystem,
        ) {
            for edge_id in &primitive.ordered_edges {
                if ctx.claimed_exclusive_edges.contains(edge_id) {
                    continue;
                }
                let Some(edge) = ctx.tvfg.edges.get(*edge_id as usize) else {
                    continue;
                };
                let actor = if edge.from != ctx.tvfg.mint_source && edge.from != ctx.tvfg.burn_sink
                {
                    ctx.tvfg.nodes.get(&edge.from).map(|node| node.address)
                } else {
                    primitive.actor
                };
                let counterparties = [edge.from, edge.to]
                    .into_iter()
                    .filter(|node_id| *node_id != ctx.tvfg.mint_source)
                    .filter(|node_id| *node_id != ctx.tvfg.burn_sink)
                    .filter_map(|node_id| ctx.tvfg.nodes.get(&node_id).map(|node| node.address))
                    .filter(|address| Some(*address) != actor)
                    .collect();
                motifs.push(Motif {
                    id: next_id,
                    kind: MotifKind::LinearTransfer,
                    status: MotifStatus::StructurallyClosed,
                    confidence: ClaimConfidence::High,
                    scope_id: scope.id,
                    actor,
                    counterparties,
                    input_edges: vec![*edge_id],
                    output_edges: Vec::new(),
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
                coverage_claims.push(CoverageClaim {
                    edge_id: *edge_id,
                    kind: CoverageClaimKind::Exclusive,
                    motif_id: next_id,
                });
                next_id = next_id.saturating_add(1);
            }
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}
