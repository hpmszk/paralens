//! Cyclic arbitrage structural detector.

use alloy_primitives::I256;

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
use crate::registry::ContractRole;

/// Converts L3 `ProfitableClosedCycle` primitives into cyclic arbitrage motifs.
pub struct CyclicArbitrageDetector;

impl Detector for CyclicArbitrageDetector {
    fn id(&self) -> DetectorId {
        2
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        primitives_in_scope(
            ctx.primitives,
            scope.id,
            StructuralPrimitiveKind::ProfitableClosedCycle,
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
            StructuralPrimitiveKind::ProfitableClosedCycle,
        ) {
            if !edges_available(&primitive.edge_ids, ctx) {
                continue;
            }
            let actor = profit_beneficiary(ctx, primitive).or(primitive.actor);

            if has_origin_uncertain(ctx.tvfg, &primitive.edge_ids) {
                motifs.push(refused_motif(scope, ctx, self, next_id, primitive, actor));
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
                kind: MotifKind::CyclicArbitrage,
                status: MotifStatus::StructurallyClosed,
                confidence: ClaimConfidence::High,
                scope_id: scope.id,
                actor,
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
            next_id = next_id.saturating_add(1);
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}

fn profit_beneficiary(
    ctx: &DetectorCtx<'_>,
    primitive: &crate::l3_structure::StructuralPrimitive,
) -> Option<alloy_primitives::Address> {
    let base_lane = ctx
        .tvfg
        .edges
        .get(*primitive.ordered_edges.first()? as usize)?
        .asset;
    let mut winner = None;
    for (node_id, deltas) in &primitive.net_deltas {
        let delta = deltas.get(&base_lane).copied().unwrap_or(I256::ZERO);
        if delta.is_positive() {
            let Some(address) = ctx.tvfg.nodes.get(node_id).map(|node| node.address) else {
                continue;
            };
            let passive = ctx
                .registry_resolver
                .resolve_contract(ctx.chain_id, address, ctx.block_number)
                .iter()
                .filter_map(|reference| ctx.registry_resolver.contract_role(reference))
                .any(is_passive_profit_role);
            if passive {
                continue;
            }
            if winner.is_some() {
                return None;
            }
            winner = Some(address);
        }
    }
    winner
}

fn is_passive_profit_role(role: ContractRole) -> bool {
    matches!(
        role,
        ContractRole::Pool
            | ContractRole::FeeCollector
            | ContractRole::Wrapper
            | ContractRole::Vault
    )
}

fn refused_motif(
    scope: &FlowScope,
    ctx: &DetectorCtx<'_>,
    detector: &CyclicArbitrageDetector,
    id: u32,
    primitive: &crate::l3_structure::StructuralPrimitive,
    actor: Option<alloy_primitives::Address>,
) -> Motif {
    Motif {
        id,
        kind: MotifKind::CyclicArbitrage,
        status: MotifStatus::Refused,
        confidence: ClaimConfidence::High,
        scope_id: scope.id,
        actor,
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
