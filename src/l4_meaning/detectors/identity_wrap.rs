//! Registry-proven native wrapper identity detector.

use alloy_primitives::Address;
use std::collections::BTreeSet;

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::AssetKind;
use crate::l3_structure::FlowScope;
use crate::l4_meaning::detector::{
    edges_available, provenance, Detector, DetectorCtx, DetectorOutput,
};
use crate::l4_meaning::motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, Motif, MotifKind, MotifStatus,
};
use crate::reconstruction::AssetId;
use crate::registry::{AssetRelationKind, ContractRole, RegistryEvidenceRef};

/// Detects native-token deposits into registry-known wrapper contracts.
pub struct IdentityWrapDetector;

impl Detector for IdentityWrapDetector {
    fn id(&self) -> DetectorId {
        10
    }

    fn version(&self) -> u32 {
        1
    }

    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool {
        scope.children.is_empty()
            && scope.edge_ids.len() >= 2
            && scope
                .edge_ids
                .iter()
                .any(|edge_id| !ctx.claimed_exclusive_edges.contains(edge_id))
    }

    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput {
        let mut motifs = Vec::new();
        let mut coverage_claims = Vec::new();
        let mut next_id = ctx.motif_id_base;
        let mut locally_claimed = BTreeSet::new();

        for native_edge_id in &scope.edge_ids {
            if locally_claimed.contains(native_edge_id) {
                continue;
            }
            let Some(native_edge) = ctx.tvfg.edges.get(*native_edge_id as usize) else {
                continue;
            };
            if native_edge.asset_kind != AssetKind::Native || native_edge.mint || native_edge.burn {
                continue;
            }

            for mint_edge_id in &scope.edge_ids {
                if native_edge_id == mint_edge_id {
                    continue;
                }
                if locally_claimed.contains(mint_edge_id) {
                    continue;
                }
                let Some(mint_edge) = ctx.tvfg.edges.get(*mint_edge_id as usize) else {
                    continue;
                };
                let candidate_edges = [*native_edge_id, *mint_edge_id];
                let candidate_edge_set = BTreeSet::from(candidate_edges);
                if !edges_available(&candidate_edge_set, ctx)
                    || mint_edge.asset_kind != AssetKind::Erc20
                    || !mint_edge.mint
                    || mint_edge.from != ctx.tvfg.mint_source
                    || native_edge.amount != mint_edge.amount
                    || native_edge.to == ctx.tvfg.burn_sink
                    || native_edge.from != mint_edge.to
                    || native_edge.provenance.frame_index.is_none()
                    || native_edge.provenance.frame_index != mint_edge.provenance.frame_index
                {
                    continue;
                }

                let wrapper = ctx.tvfg.nodes[&native_edge.to].address;
                if !mint_emitted_by_wrapper(mint_edge, wrapper, ctx) {
                    continue;
                }

                let (registry_evidence, relation_protocol) = native_wrapper_evidence(ctx, wrapper);
                if registry_evidence.is_empty()
                    || !wrapper_contract_matches(ctx, wrapper, relation_protocol.as_deref())
                {
                    continue;
                }

                let actor = ctx
                    .tvfg
                    .nodes
                    .get(&native_edge.from)
                    .map(|node| node.address);
                motifs.push(Motif {
                    id: next_id,
                    kind: MotifKind::IdentityWrap,
                    status: MotifStatus::Proven,
                    confidence: ClaimConfidence::High,
                    scope_id: scope.id,
                    actor,
                    counterparties: vec![wrapper],
                    input_edges: vec![*native_edge_id],
                    output_edges: vec![*mint_edge_id],
                    fee_edges: Vec::new(),
                    envelope_shared_edges: Vec::new(),
                    residual_edges: Vec::new(),
                    non_value_events: Vec::new(),
                    structural_primitives: Vec::new(),
                    registry_evidence,
                    evidence: candidate_edges.into_iter().map(EvidenceRef::Edge).collect(),
                    provenance: provenance(ctx, self),
                    refusal_reasons: Vec::new(),
                    mechanism: false,
                });
                coverage_claims.extend(candidate_edges.into_iter().map(|edge_id| CoverageClaim {
                    edge_id,
                    kind: CoverageClaimKind::Exclusive,
                    motif_id: next_id,
                }));
                locally_claimed.extend(candidate_edge_set);
                next_id = next_id.saturating_add(1);
                break;
            }
        }

        DetectorOutput {
            motifs,
            coverage_claims,
        }
    }
}

fn native_wrapper_evidence(
    ctx: &DetectorCtx<'_>,
    wrapper: Address,
) -> (Vec<RegistryEvidenceRef>, Option<String>) {
    let mut relation_protocol = None;
    let evidence: Vec<_> = ctx
        .registry_resolver
        .resolve_asset(ctx.chain_id, AssetId::NativeEth, ctx.block_number)
        .into_iter()
        .filter(|reference| {
            ctx.registry_resolver.asset_relation_kind(reference)
                == Some(AssetRelationKind::NativeWrapper)
                && ctx.registry_resolver.asset_relation_controller(reference) == Some(wrapper)
        })
        .inspect(|reference| {
            if relation_protocol.is_none() {
                relation_protocol = ctx.registry_resolver.protocol(reference);
            }
        })
        .collect();
    (evidence, relation_protocol)
}

fn wrapper_contract_matches(
    ctx: &DetectorCtx<'_>,
    wrapper: Address,
    relation_protocol: Option<&str>,
) -> bool {
    ctx.registry_resolver
        .resolve_contract(ctx.chain_id, wrapper, ctx.block_number)
        .iter()
        .any(|reference| {
            ctx.registry_resolver.contract_role(reference) == Some(ContractRole::Wrapper)
                && relation_protocol.map_or(true, |protocol| {
                    ctx.registry_resolver.protocol(reference).as_deref() == Some(protocol)
                })
        })
}

fn mint_emitted_by_wrapper(
    edge: &crate::l2_ledger::tvfg::Edge,
    wrapper: Address,
    ctx: &DetectorCtx<'_>,
) -> bool {
    edge.provenance.emitter == Some(wrapper)
        || edge.provenance.storage_host == Some(wrapper)
        || edge
            .provenance
            .log_index
            .and_then(|log_index| ctx.logs.iter().find(|log| log.log_index == log_index))
            .is_some_and(|log| log.address == wrapper)
}
