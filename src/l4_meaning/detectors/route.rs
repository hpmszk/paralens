//! Transaction route structural detector.

use std::collections::BTreeSet;

use crate::l2_ledger::tvfg::EdgeId;
use crate::l3_structure::{has_multi_venue_price_convergence, FlowScope, StructuralPrimitiveKind};
use crate::l4_meaning::detector::{
    edges_available, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::detectors::{
    classify_actor_edges, counterparties_for_primitive, primitives_in_scope,
};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
};

/// Converts aggregate L3 transaction routes into route-level multi-hop motifs.
pub struct TransactionRouteDetector;

impl Detector for TransactionRouteDetector {
    fn id(&self) -> DetectorId {
        8
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::TransactionRoute,
        )
        .any(|primitive| {
            primitive
                .edge_ids
                .iter()
                .any(|edge_id| scope.edge_ids.contains(edge_id))
                && edges_available(&primitive.edge_ids, ctx)
        })
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        let mut motifs = Vec::new();
        let mut coverage_claims = Vec::new();
        let mut next_id = ctx.motif_id_base;
        let mut locally_claimed = BTreeSet::<EdgeId>::new();

        for primitive in primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::TransactionRoute,
        ) {
            if !primitive
                .edge_ids
                .iter()
                .any(|edge_id| scope.edge_ids.contains(edge_id))
                || !edges_available(&primitive.edge_ids, ctx)
                || primitive
                    .edge_ids
                    .iter()
                    .any(|edge_id| locally_claimed.contains(edge_id))
            {
                continue;
            }
            let (input_edges, output_edges) = classify_actor_edges(ctx.tvfg, primitive);
            let kind = if has_multi_venue_price_convergence(ctx.tvfg, primitive) {
                MotifKind::CrossPoolPriceConvergence
            } else {
                MotifKind::StructuralMultiHopExchange
            };
            motifs.push(Motif {
                id: next_id,
                kind,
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
                mechanism: false,
            });
            coverage_claims.extend(primitive.ordered_edges.iter().map(|edge_id| CoverageClaim {
                edge_id: *edge_id,
                kind: CoverageClaimKind::Exclusive,
                motif_id: next_id,
            }));
            locally_claimed.extend(primitive.ordered_edges.iter().copied());
            next_id = next_id.saturating_add(1);
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}
