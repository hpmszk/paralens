//! L4 meaning resolution and structural motif detection.

use std::collections::{BTreeMap, BTreeSet};

use crate::l1_evidence::Evidence;
use crate::l2_ledger::tvfg::TVFG;
use crate::l3_structure::{L3Structure, ScopeId};
use crate::l4_meaning::detector::{run_detectors, Detector};
use crate::l4_meaning::detectors::{
    ClosedValueFlowDetector, CyclicArbitrageDetector, CyclicExchangeDetector, IdentityWrapDetector,
    LinearTransferDetector, StructuralExchangeDetector, StructuralMultiHopExchangeDetector,
    StructuralRoundTripDetector, StructuralSplitExchangeDetector, TransactionRevertedDetector,
    TransactionRouteDetector,
};
use crate::registry::{RegistryResolver, RegistrySnapshotId};

pub mod detector;
pub mod detectors;
pub mod motif;
pub mod semantic;

pub use detector::{DetectorCtx, DetectorOutput};
pub use motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, EdgeCoverage, Motif, MotifId,
    MotifKind, MotifProvenance, MotifStatus, ResidualReason,
};
pub use semantic::{SemanticAnnotations, SemanticScope, SemanticScopeKind};

/// L4 unsupported reason summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum L4UnsupportedReason {
    /// An edge coverage invariant failed.
    CoverageInvariantViolation,
}

/// L4 quality summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L4Quality {
    /// Number of structural motifs emitted without registry evidence.
    pub structural_motifs_without_registry: usize,
    /// Unsupported L4 reasons observed during detection.
    pub unsupported_reasons: BTreeSet<L4UnsupportedReason>,
}

/// L4 meaning artifact produced from L3 structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L4Meaning {
    /// Registry-backed semantic annotations. Empty for structural-only Phase 2.
    pub annotations: SemanticAnnotations,
    /// Semantic scopes grouped by their refined L3 scope.
    pub semantic_scopes: BTreeMap<ScopeId, Vec<SemanticScope>>,
    /// Motifs emitted by L4 detectors.
    pub motifs: Vec<Motif>,
    /// Per-scope deterministic edge coverage.
    pub edge_coverage: BTreeMap<ScopeId, EdgeCoverage>,
    /// L4 quality summary.
    pub quality: L4Quality,
}

/// Options for building L4 meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L4BuildOptions {
    /// Registry snapshot id for motif provenance.
    pub registry_snapshot_id: RegistrySnapshotId,
    /// Whether the analyzed transaction reverted.
    pub tx_reverted: bool,
}

impl Default for L4BuildOptions {
    fn default() -> Self {
        Self {
            registry_snapshot_id: String::new(),
            tx_reverted: false,
        }
    }
}

/// Build L4 meaning from L3 structure using structural detectors only.
#[must_use]
pub fn build_l4_meaning(
    tvfg: &TVFG,
    structure: &L3Structure,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
) -> L4Meaning {
    build_l4_meaning_with_options(
        tvfg,
        structure,
        resolver,
        chain_id,
        block,
        &L4BuildOptions::default(),
    )
}

/// Build L4 meaning from L1 evidence, L2 ledger, and L3 structure with explicit build options.
#[must_use]
pub fn build_l4_meaning_from_evidence(
    evidence: &Evidence,
    tvfg: &TVFG,
    structure: &L3Structure,
    resolver: &dyn RegistryResolver,
    options: &L4BuildOptions,
) -> L4Meaning {
    build_l4_meaning_impl(
        Some(evidence),
        tvfg,
        structure,
        resolver,
        evidence.tx.chain_id,
        evidence.tx.block_number,
        options,
    )
}

/// Backcompat: build L4 meaning with explicit chain/block but no L1 evidence.
#[must_use]
pub fn build_l4_meaning_with_options(
    tvfg: &TVFG,
    structure: &L3Structure,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
    options: &L4BuildOptions,
) -> L4Meaning {
    build_l4_meaning_impl(None, tvfg, structure, resolver, chain_id, block, options)
}

fn build_l4_meaning_impl(
    evidence: Option<&Evidence>,
    tvfg: &TVFG,
    structure: &L3Structure,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
    options: &L4BuildOptions,
) -> L4Meaning {
    let detectors = structural_detectors();
    let (mut motifs, edge_coverage) = run_detectors(
        tvfg,
        &structure.scopes,
        &structure.primitives,
        &structure.non_value_events,
        evidence
            .map(|evidence| evidence.logs.as_slice())
            .unwrap_or(&[]),
        evidence
            .map(|evidence| evidence.frames.as_slice())
            .unwrap_or(&[]),
        resolver,
        chain_id,
        block,
        &structure.quality,
        &options.registry_snapshot_id,
        options.tx_reverted,
        &detectors,
    );
    let annotations =
        semantic::build_semantic_annotations(evidence, tvfg, resolver, chain_id, block);
    semantic::apply_semantic_upgrades(&mut motifs, structure, &annotations, resolver);
    let semantic_scopes =
        semantic::build_semantic_scopes(evidence, tvfg, structure, &annotations, resolver);
    let mut semantic_motifs = semantic::semantic_motifs(
        evidence,
        structure,
        tvfg,
        &annotations,
        resolver,
        &options.registry_snapshot_id,
        motifs
            .iter()
            .map(|motif| motif.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1),
        &motifs,
    );
    motifs.append(&mut semantic_motifs);
    motifs.sort_by_key(|motif| (motif.scope_id, motif.id));
    subordinate_instrumental_wraps(&mut motifs);
    let structural_motifs_without_registry = motifs
        .iter()
        .filter(|motif| {
            motif.status == MotifStatus::StructurallyClosed && motif.registry_evidence.is_empty()
        })
        .count();

    L4Meaning {
        annotations,
        semantic_scopes,
        motifs,
        edge_coverage,
        quality: L4Quality {
            structural_motifs_without_registry,
            unsupported_reasons: BTreeSet::new(),
        },
    }
}

/// Mark IdentityWrap / IdentityUnwrap motifs as subordinated mechanisms when
/// any of their edges overlap with an exchange-family motif's edges.
///
/// A wrap/unwrap that feeds into or drains from an exchange is not an
/// independent user intent — it is instrumental plumbing.  Marking it
/// `mechanism = true` keeps it in the audit trail but excludes it from L5
/// primary/secondary intent composition.
fn subordinate_instrumental_wraps(motifs: &mut [Motif]) {
    use crate::l2_ledger::tvfg::EdgeId;

    fn is_exchange_kind(kind: MotifKind) -> bool {
        matches!(
            kind,
            MotifKind::StructuralExchange
                | MotifKind::ProtocolSwap
                | MotifKind::StructuralSplitExchange
                | MotifKind::ProtocolSplitSwap
                | MotifKind::StructuralMultiHopExchange
                | MotifKind::ProtocolMultiHopExchange
                | MotifKind::CrossPoolPriceConvergence
                | MotifKind::CyclicExchange
                | MotifKind::CyclicArbitrage
        )
    }

    // Collect all edges that belong to exchange-family motifs.
    let exchange_edges: BTreeSet<EdgeId> = motifs
        .iter()
        .filter(|m| is_exchange_kind(m.kind))
        .flat_map(|m| {
            m.input_edges
                .iter()
                .chain(m.output_edges.iter())
                .chain(m.fee_edges.iter())
                .chain(m.envelope_shared_edges.iter())
        })
        .copied()
        .collect();

    if exchange_edges.is_empty() {
        return;
    }

    for motif in motifs.iter_mut() {
        if !matches!(
            motif.kind,
            MotifKind::IdentityWrap | MotifKind::IdentityUnwrap
        ) {
            continue;
        }
        let overlaps = motif
            .input_edges
            .iter()
            .chain(motif.output_edges.iter())
            .any(|e| exchange_edges.contains(e));
        // A wrap/unwrap with no value-flow edges is log-only evidence of
        // ETH<->WETH conversion (e.g. a WETH `Withdrawal` that the TVFG could
        // not bind to a movement). It carries no independent value flow, so in a
        // transaction that already contains exchange motifs it is instrumental
        // plumbing rather than a standalone intent. Subordinate it the same way
        // as one whose edges overlap an exchange.
        let edgeless = motif.input_edges.is_empty() && motif.output_edges.is_empty();
        if overlaps || edgeless {
            motif.mechanism = true;
        }
    }
}

fn structural_detectors() -> Vec<Box<dyn Detector>> {
    vec![
        Box::new(TransactionRevertedDetector),
        Box::new(CyclicArbitrageDetector),
        Box::new(CyclicExchangeDetector),
        Box::new(TransactionRouteDetector),
        Box::new(StructuralRoundTripDetector),
        Box::new(StructuralSplitExchangeDetector),
        Box::new(StructuralMultiHopExchangeDetector),
        Box::new(StructuralExchangeDetector),
        Box::new(ClosedValueFlowDetector),
        Box::new(IdentityWrapDetector),
        Box::new(LinearTransferDetector),
    ]
}
