//! Structural split exchange detector.

use std::collections::{BTreeMap, BTreeSet};

use crate::l3_structure::{FlowScope, StructuralPrimitiveKind};
use crate::l4_meaning::detector::{
    edges_available, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::detectors::{
    actor_lane_signature, addresses_for_nodes, classify_actor_edges, disjoint_counterparties,
    primitives_in_scope,
};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
};

/// Combines compatible L3 `ExchangeLeg` primitives into split exchange motifs.
pub struct StructuralSplitExchangeDetector;

impl Detector for StructuralSplitExchangeDetector {
    fn id(&self) -> DetectorId {
        9
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        grouped_legs(scope.id, ctx)
            .values()
            .any(|legs| legs.len() >= 2 && disjoint_counterparties(ctx.tvfg, legs))
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        let mut motifs = Vec::new();
        let mut coverage_claims = Vec::new();
        let mut next_id = ctx.motif_id_base;
        let mut consumed_primitives = BTreeSet::new();

        for ((actor, _, _), legs) in grouped_legs(scope.id, ctx) {
            if legs.len() < 2 || !disjoint_counterparties(ctx.tvfg, &legs) {
                continue;
            }
            if legs.iter().any(|leg| {
                consumed_primitives.contains(&leg.id) || !edges_available(&leg.edge_ids, ctx)
            }) {
                continue;
            }

            let mut input_edges = Vec::new();
            let mut output_edges = Vec::new();
            let mut all_edges = Vec::new();
            let mut counterparties = BTreeSet::new();
            let mut structural_primitives = Vec::new();
            let mut evidence = Vec::new();

            for leg in &legs {
                let (leg_inputs, leg_outputs) = classify_actor_edges(ctx.tvfg, leg);
                input_edges.extend(leg_inputs);
                output_edges.extend(leg_outputs);
                all_edges.extend(leg.ordered_edges.iter().copied());
                structural_primitives.push(leg.id);
                evidence.extend(leg.evidence.iter().copied());

                let actor_node = ctx.tvfg.by_address.get(&actor).copied();
                for node_id in &leg.participant_nodes {
                    if Some(*node_id) != actor_node {
                        counterparties.insert(*node_id);
                    }
                }
                consumed_primitives.insert(leg.id);
            }

            input_edges.sort_unstable();
            input_edges.dedup();
            output_edges.sort_unstable();
            output_edges.dedup();
            all_edges.sort_unstable();
            all_edges.dedup();
            structural_primitives.sort_unstable();
            evidence.sort();
            evidence.dedup();

            motifs.push(Motif {
                id: next_id,
                kind: MotifKind::StructuralSplitExchange,
                status: MotifStatus::StructurallyClosed,
                confidence: ClaimConfidence::High,
                scope_id: scope.id,
                actor: Some(actor),
                counterparties: addresses_for_nodes(ctx.tvfg, &counterparties),
                input_edges,
                output_edges,
                fee_edges: Vec::new(),
                envelope_shared_edges: Vec::new(),
                residual_edges: Vec::new(),
                non_value_events: Vec::new(),
                structural_primitives,
                registry_evidence: Vec::new(),
                evidence,
                provenance: provenance(ctx, self),
                refusal_reasons: Vec::new(),
                mechanism: false,
            });
            coverage_claims.extend(all_edges.iter().map(|edge_id| CoverageClaim {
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

fn grouped_legs<'a>(
    scope_id: u32,
    ctx: &'a DetectorCtx<'_>,
) -> BTreeMap<
    (
        alloy_primitives::Address,
        alloy_primitives::B256,
        alloy_primitives::B256,
    ),
    Vec<&'a crate::l3_structure::StructuralPrimitive>,
> {
    let mut groups = BTreeMap::new();
    for primitive in primitives_in_scope(
        ctx.primitives,
        scope_id,
        StructuralPrimitiveKind::ExchangeLeg,
    ) {
        if !edges_available(&primitive.edge_ids, ctx) {
            continue;
        }
        if let Some(signature) = actor_lane_signature(ctx.tvfg, primitive) {
            groups
                .entry(signature)
                .or_insert_with(Vec::new)
                .push(primitive);
        }
    }
    groups
}
