//! L4 detector trait and orchestration.

use std::collections::{BTreeMap, BTreeSet};

use crate::l1_evidence::OpaqueNonValueEvent;
use crate::l2_ledger::tvfg::{EdgeId, TVFG};
use crate::l3_structure::{
    FlowScope, L3StructuralQuality, ScopeId, ScopeTree, StructuralPrimitive,
};
use crate::l4_meaning::motif::{
    CoverageClaim, CoverageClaimKind, DetectorId, EdgeCoverage, Motif, MotifId, MotifProvenance,
    ResidualReason,
};
use crate::reconstruction::attribution::AttributedLog;
use crate::registry::{RegistryResolver, RegistrySnapshotId};

/// A typed L4 predicate over one flow scope.
pub trait Detector {
    /// Stable detector id.
    fn id(&self) -> DetectorId;

    /// Detector implementation version.
    fn version(&self) -> u32;

    /// Whether this detector has relevant inputs in the scope.
    fn applicable(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> bool;

    /// Run detection for the scope.
    fn detect(&self, scope: &FlowScope, ctx: &DetectorCtx<'_>) -> DetectorOutput;
}

/// Immutable context shared with L4 detectors.
pub struct DetectorCtx<'a> {
    /// Token value flow graph.
    pub tvfg: &'a TVFG,
    /// L3 scope tree.
    pub scopes: &'a ScopeTree,
    /// L3 structural primitives.
    pub primitives: &'a [StructuralPrimitive],
    /// Opaque non-value events.
    pub non_value_events: &'a [OpaqueNonValueEvent],
    /// Attributed logs.
    pub logs: &'a [AttributedLog],
    /// Execution frames.
    pub frames: &'a [crate::reconstruction::attribution::ExecutionFrame],
    /// Registry resolver.
    pub registry_resolver: &'a dyn RegistryResolver,
    /// Chain id.
    pub chain_id: u64,
    /// Block number.
    pub block_number: u64,
    /// L3 evidence/structural quality.
    pub evidence_quality: &'a L3StructuralQuality,
    /// Registry snapshot id used for motif provenance.
    pub registry_snapshot_id: &'a RegistrySnapshotId,
    /// Whether the transaction reverted.
    pub tx_reverted: bool,
    /// First motif id available to the detector invocation.
    pub motif_id_base: MotifId,
    /// Edges already claimed exclusively by higher-priority detectors in this scope.
    pub claimed_exclusive_edges: &'a BTreeSet<EdgeId>,
}

/// Output from a detector invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetectorOutput {
    /// Motifs emitted by the detector.
    pub motifs: Vec<Motif>,
    /// Edge coverage claims emitted by the detector.
    pub coverage_claims: Vec<CoverageClaim>,
}

/// Run detectors over leaf scopes and enforce coverage invariants.
#[must_use]
pub fn run_detectors(
    tvfg: &TVFG,
    scopes: &ScopeTree,
    primitives: &[StructuralPrimitive],
    non_value_events: &[OpaqueNonValueEvent],
    logs: &[AttributedLog],
    frames: &[crate::reconstruction::attribution::ExecutionFrame],
    registry_resolver: &dyn RegistryResolver,
    chain_id: u64,
    block_number: u64,
    evidence_quality: &L3StructuralQuality,
    registry_snapshot_id: &RegistrySnapshotId,
    tx_reverted: bool,
    detectors: &[Box<dyn Detector>],
) -> (Vec<Motif>, BTreeMap<ScopeId, EdgeCoverage>) {
    let mut next_motif_id = 0;
    let mut all_motifs = Vec::new();
    let mut coverage_by_scope = BTreeMap::new();

    for scope_id in leaf_scope_ids(scopes) {
        let Some(scope) = scopes.scopes.get(&scope_id) else {
            continue;
        };
        let mut claims = Vec::new();
        let mut claimed_exclusive_edges = BTreeSet::new();

        for detector in detectors {
            let ctx = DetectorCtx {
                tvfg,
                scopes,
                primitives,
                non_value_events,
                logs,
                frames,
                registry_resolver,
                chain_id,
                block_number,
                evidence_quality,
                registry_snapshot_id,
                tx_reverted,
                motif_id_base: next_motif_id,
                claimed_exclusive_edges: &claimed_exclusive_edges,
            };
            if !detector.applicable(scope, &ctx) {
                continue;
            }

            let output = detector.detect(scope, &ctx);
            for claim in &output.coverage_claims {
                if matches!(claim.kind, CoverageClaimKind::Exclusive) {
                    claimed_exclusive_edges.insert(claim.edge_id);
                }
            }
            if let Some(max_id) = output.motifs.iter().map(|motif| motif.id).max() {
                next_motif_id = max_id.saturating_add(1);
            }
            claims.extend(output.coverage_claims);
            all_motifs.extend(output.motifs);
        }

        let coverage = build_edge_coverage(scope, &claims, &mut all_motifs, &mut next_motif_id);
        coverage_by_scope.insert(scope.id, coverage);
    }

    all_motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
    (all_motifs, coverage_by_scope)
}

/// Return deterministic leaf scope ids from the edge-to-leaf map.
#[must_use]
pub fn leaf_scope_ids(scopes: &ScopeTree) -> Vec<ScopeId> {
    let leaf_ids: Vec<ScopeId> = scopes
        .edge_to_leaf
        .values()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if leaf_ids.is_empty() {
        vec![scopes.root]
    } else {
        leaf_ids
    }
}

fn build_edge_coverage(
    scope: &FlowScope,
    claims: &[CoverageClaim],
    motifs: &mut Vec<Motif>,
    next_motif_id: &mut MotifId,
) -> EdgeCoverage {
    let mut coverage = EdgeCoverage {
        scope_id: scope.id,
        exclusive: BTreeMap::new(),
        envelope_shared: BTreeMap::new(),
        typed_residual: BTreeMap::new(),
        unclassified: scope.edge_ids.clone(),
    };

    for claim in claims {
        if !scope.edge_ids.contains(&claim.edge_id) {
            continue;
        }
        match claim.kind {
            CoverageClaimKind::Exclusive => {
                if coverage.exclusive.contains_key(&claim.edge_id)
                    || coverage.typed_residual.contains_key(&claim.edge_id)
                {
                    coverage_violation(scope.id, claim.edge_id, motifs, next_motif_id);
                    continue;
                }
                coverage.exclusive.insert(claim.edge_id, claim.motif_id);
                coverage.unclassified.remove(&claim.edge_id);
            }
            CoverageClaimKind::EnvelopeShared { parent_motif_id } => {
                coverage
                    .envelope_shared
                    .entry(claim.edge_id)
                    .or_default()
                    .extend([claim.motif_id, parent_motif_id]);
                coverage.exclusive.remove(&claim.edge_id);
                coverage.unclassified.remove(&claim.edge_id);
            }
            CoverageClaimKind::Residual { reason } => {
                if coverage.exclusive.contains_key(&claim.edge_id) {
                    coverage_violation(scope.id, claim.edge_id, motifs, next_motif_id);
                    continue;
                }
                coverage.typed_residual.insert(claim.edge_id, reason);
                coverage.unclassified.remove(&claim.edge_id);
            }
        }
    }

    let unclaimed: Vec<EdgeId> = coverage.unclassified.iter().copied().collect();
    for edge_id in unclaimed {
        coverage
            .typed_residual
            .insert(edge_id, ResidualReason::UnknownButTraced);
        coverage.unclassified.remove(&edge_id);
    }

    if !coverage.unclassified.is_empty() {
        #[cfg(debug_assertions)]
        panic!(
            "L4 coverage invariant violation: scope {} has unclassified edges {:?}",
            scope.id, coverage.unclassified
        );
        #[cfg(not(debug_assertions))]
        {
            coverage_violation(
                scope.id,
                *coverage.unclassified.iter().next().unwrap_or(&0),
                motifs,
                next_motif_id,
            );
            coverage.unclassified.clear();
        }
    }

    coverage
}

fn coverage_violation(
    scope_id: ScopeId,
    edge_id: EdgeId,
    _motifs: &mut Vec<Motif>,
    _next_motif_id: &mut MotifId,
) {
    #[cfg(debug_assertions)]
    panic!("L4 coverage claim conflict in scope {scope_id} for edge {edge_id}");

    #[cfg(not(debug_assertions))]
    {
        let motif_id = *_next_motif_id;
        *_next_motif_id = _next_motif_id.saturating_add(1);
        _motifs.push(Motif {
            id: motif_id,
            kind: crate::l4_meaning::motif::MotifKind::LinearTransfer,
            status: crate::l4_meaning::motif::MotifStatus::Refused,
            confidence: crate::l4_meaning::motif::ClaimConfidence::Low,
            scope_id,
            actor: None,
            counterparties: Vec::new(),
            input_edges: Vec::new(),
            output_edges: Vec::new(),
            fee_edges: Vec::new(),
            envelope_shared_edges: Vec::new(),
            residual_edges: vec![edge_id],
            non_value_events: Vec::new(),
            structural_primitives: Vec::new(),
            registry_evidence: Vec::new(),
            evidence: Vec::new(),
            provenance: MotifProvenance {
                registry_snapshot_id: String::new(),
                detector_version: 0,
                detector_id: 0,
            },
            refusal_reasons: vec![crate::l3_structure::RefusalReason::CoverageInvariantViolation],
            mechanism: false,
        });
    }
}

/// Build common motif provenance for a detector.
#[must_use]
pub fn provenance(ctx: &DetectorCtx<'_>, detector: &dyn Detector) -> MotifProvenance {
    MotifProvenance {
        registry_snapshot_id: ctx.registry_snapshot_id.clone(),
        detector_version: detector.version(),
        detector_id: detector.id(),
    }
}

/// Check whether all candidate edges are still available for exclusive claiming.
#[must_use]
pub fn edges_available(edge_ids: &BTreeSet<EdgeId>, ctx: &DetectorCtx<'_>) -> bool {
    edge_ids
        .iter()
        .all(|edge_id| !ctx.claimed_exclusive_edges.contains(edge_id))
}

/// Check whether any listed edge has uncertain origin.
#[must_use]
pub fn has_origin_uncertain(tvfg: &TVFG, edge_ids: &BTreeSet<EdgeId>) -> bool {
    edge_ids.iter().any(|edge_id| {
        tvfg.edges
            .get(*edge_id as usize)
            .is_some_and(|edge| edge.provenance.origin_uncertain)
    })
}
