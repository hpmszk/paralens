//! L4 meaning resolution and structural motif detection.

use std::collections::{BTreeMap, BTreeSet};

use crate::l2_ledger::tvfg::TVFG;
use crate::l3_structure::{L3Structure, ScopeId};
use crate::l4_meaning::detector::{run_detectors, Detector};
use crate::l4_meaning::detectors::{
    CyclicArbitrageDetector, LinearTransferDetector, StructuralExchangeDetector,
    StructuralMultiHopExchangeDetector, StructuralRoundTripDetector,
    StructuralSplitExchangeDetector, TransactionRevertedDetector,
};
use crate::registry::{RegistryEvidenceRef, RegistryResolver, RegistrySnapshotId};

pub mod detector;
pub mod detectors;
pub mod motif;

pub use detector::{DetectorCtx, DetectorOutput};
pub use motif::{
    ClaimConfidence, CoverageClaim, CoverageClaimKind, DetectorId, EdgeCoverage, Motif, MotifId,
    MotifKind, MotifProvenance, MotifStatus, ResidualReason,
};

/// L4 semantic annotations. Empty until registry-backed semantic resolution is implemented.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SemanticAnnotations {
    /// Registry evidence by arbitrary annotation key.
    pub registry_evidence: BTreeMap<String, Vec<RegistryEvidenceRef>>,
}

/// L4 semantic scope. Empty placeholder until Phase 6 semantic scopes are implemented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticScope {
    /// L3 scope refined by this semantic scope.
    pub scope_id: ScopeId,
}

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
    /// Semantic scopes. Empty until Phase 6.
    pub semantic_scopes: BTreeMap<ScopeId, SemanticScope>,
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

/// Build L4 meaning from L3 structure with explicit build options.
#[must_use]
pub fn build_l4_meaning_with_options(
    tvfg: &TVFG,
    structure: &L3Structure,
    resolver: &dyn RegistryResolver,
    chain_id: u64,
    block: u64,
    options: &L4BuildOptions,
) -> L4Meaning {
    let detectors = structural_detectors();
    let (motifs, edge_coverage) = run_detectors(
        tvfg,
        &structure.scopes,
        &structure.primitives,
        &structure.non_value_events,
        &[],
        resolver,
        chain_id,
        block,
        &structure.quality,
        &options.registry_snapshot_id,
        options.tx_reverted,
        &detectors,
    );
    let structural_motifs_without_registry = motifs
        .iter()
        .filter(|motif| {
            motif.status == MotifStatus::StructurallyClosed && motif.registry_evidence.is_empty()
        })
        .count();

    L4Meaning {
        annotations: SemanticAnnotations::default(),
        semantic_scopes: BTreeMap::new(),
        motifs,
        edge_coverage,
        quality: L4Quality {
            structural_motifs_without_registry,
            unsupported_reasons: BTreeSet::new(),
        },
    }
}

fn structural_detectors() -> Vec<Box<dyn Detector>> {
    vec![
        Box::new(TransactionRevertedDetector),
        Box::new(CyclicArbitrageDetector),
        Box::new(StructuralRoundTripDetector),
        Box::new(StructuralSplitExchangeDetector),
        Box::new(StructuralMultiHopExchangeDetector),
        Box::new(StructuralExchangeDetector),
        Box::new(LinearTransferDetector),
    ]
}
