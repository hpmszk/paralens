//! Canonical L4 motif and edge coverage types.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::Address;

use crate::l1_evidence::{EvidenceRef, NonValueEventId};
use crate::l2_ledger::tvfg::EdgeId;
use crate::l3_structure::{RefusalReason, ScopeId, StructuralPrimitiveId};
use crate::registry::{RegistryEvidenceRef, RegistrySnapshotId};

/// Stable identifier assigned to a motif within an L4 analysis.
pub type MotifId = u32;

/// Stable identifier for an L4 detector implementation.
pub type DetectorId = u32;

/// Evidence confidence for an L4 claim.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ClaimConfidence {
    /// Claim is closed by registry-grade evidence or a declared structural invariant.
    High,
    /// Claim is structurally or semantically partial but not contradicted.
    Medium,
    /// Claim is only a weak candidate or diagnostic hint.
    Low,
}

/// A typed L4 motif over one flow scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Motif {
    /// Scope-local deterministic motif id.
    pub id: MotifId,
    /// The motif kind emitted by the detector.
    pub kind: MotifKind,
    /// Proof status of the motif.
    pub status: MotifStatus,
    /// Claim confidence. Structural motifs are emitted with `High`.
    pub confidence: ClaimConfidence,
    /// L3 scope this motif belongs to.
    pub scope_id: ScopeId,
    /// Scope-scoped economic actor when uniquely known.
    pub actor: Option<Address>,
    /// Counterparty addresses cited by the motif.
    pub counterparties: Vec<Address>,
    /// Edges representing actor inputs.
    pub input_edges: Vec<EdgeId>,
    /// Edges representing actor outputs.
    pub output_edges: Vec<EdgeId>,
    /// Explicit fee edges.
    pub fee_edges: Vec<EdgeId>,
    /// Edges intentionally shared with an enclosing envelope.
    pub envelope_shared_edges: Vec<EdgeId>,
    /// Edges in scope that are residual for this motif.
    pub residual_edges: Vec<EdgeId>,
    /// Non-value events cited by this motif.
    pub non_value_events: Vec<NonValueEventId>,
    /// L3 structural primitives consumed by this motif.
    pub structural_primitives: Vec<StructuralPrimitiveId>,
    /// Registry evidence cited by this motif.
    pub registry_evidence: Vec<RegistryEvidenceRef>,
    /// L1/L2/L3 evidence cited by this motif.
    pub evidence: Vec<EvidenceRef>,
    /// Detector and registry snapshot provenance.
    pub provenance: MotifProvenance,
    /// Typed refusal reasons when `status == Refused`.
    pub refusal_reasons: Vec<RefusalReason>,
    /// When `true`, this motif is a subordinated mechanism (e.g., a wrap/unwrap
    /// that is instrumental to an enclosing exchange) and should be excluded from
    /// L5 primary/secondary intent composition. Remains in the full audit trail.
    pub mechanism: bool,
}

/// Canonical L4 motif kinds implemented in the structural framework.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MotifKind {
    /// A single structurally closed transfer edge.
    LinearTransfer,
    /// A single registry-independent exchange leg.
    StructuralExchange,
    /// A registry-proven protocol swap.
    ProtocolSwap,
    /// Multiple exchange legs sharing the same actor input/output lanes.
    StructuralSplitExchange,
    /// A registry-proven split swap.
    ProtocolSplitSwap,
    /// A registry-independent multi-hop exchange route.
    StructuralMultiHopExchange,
    /// A registry-proven multi-hop exchange route.
    ProtocolMultiHopExchange,
    /// A structurally observed multi-venue route consistent with price convergence.
    CrossPoolPriceConvergence,
    /// A closed cycle without same-lane profit proof.
    CyclicExchange,
    /// A closed traced value system without a stronger structural classification.
    ClosedValueFlow,
    /// A profitable closed same-lane cycle.
    CyclicArbitrage,
    /// A registry-proven native-to-wrapper conversion.
    IdentityWrap,
    /// A registry-proven wrapper-to-native conversion.
    IdentityUnwrap,
    /// A structurally closed borrow/repay envelope.
    StructuralRoundTrip,
    /// A registry-proven flash-loan borrow/repay envelope.
    FlashLoan,
    /// A registry-proven loan refinancing.
    LoanRefinanced,
    /// A registry-proven liquidity add/supply.
    LiquidityAdd,
    /// A registry-proven liquidity remove.
    LiquidityRemove,
    /// A MEV form of liquidation.
    LiquidationArbitrage,
    /// A registry-proven lending deposit/supply.
    LendingDeposit,
    /// A registry-proven lending withdraw/redeem.
    LendingWithdraw,
    /// A registry-proven borrow.
    Borrow,
    /// A registry-proven repay.
    Repay,
    /// A registry-proven liquidation.
    Liquidate,
    /// A registry-proven local bridge deposit.
    BridgeDepositLocal,
    /// A registry-proven local bridge withdrawal.
    BridgeWithdrawLocal,
    /// A registry-proven NFT sale settlement.
    NftSale,
    /// A closed NFT payment shape without marketplace proof.
    NftPaymentCandidate,
    /// ERC-20/721 approval grant.
    ApprovalGrant,
    /// ERC-20/721 approval revoke.
    ApprovalRevoke,
    /// ERC-721/1155 operator approval grant.
    ApprovalForAllGrant,
    /// Permit or Permit2 signature-transfer authorization.
    Permit,
    /// A DEX limit/intent order placement (e.g. CoW Protocol EthFlow): an asset is
    /// escrowed for later off-chain solver settlement. No swap executes here.
    DexLimitOrderPlacement,
    /// A transaction-level reverted execution marker.
    TransactionReverted,
}

/// Proof status of an L4 motif.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MotifStatus {
    /// Motif is closed by structural invariants only.
    StructurallyClosed,
    /// Motif is closed by registry/protocol evidence.
    Proven,
    /// Motif is a non-primary candidate.
    Candidate,
    /// Motif predicate was attempted and explicitly refused.
    Refused,
}

/// Provenance for an L4 detector claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotifProvenance {
    /// Registry snapshot used for semantic resolution.
    pub registry_snapshot_id: RegistrySnapshotId,
    /// Detector implementation version.
    pub detector_version: u32,
    /// Detector id.
    pub detector_id: DetectorId,
}

/// Per-scope economic edge coverage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeCoverage {
    /// Scope whose edges are covered.
    pub scope_id: ScopeId,
    /// Edges exclusively consumed by one motif.
    pub exclusive: BTreeMap<EdgeId, MotifId>,
    /// Edges explicitly shared with envelope motifs.
    pub envelope_shared: BTreeMap<EdgeId, BTreeSet<MotifId>>,
    /// Edges intentionally left as typed residuals.
    pub typed_residual: BTreeMap<EdgeId, ResidualReason>,
    /// Bug detector: must be empty after coverage enforcement.
    pub unclassified: BTreeSet<EdgeId>,
}

/// Typed residual reason for an L4 edge coverage entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResidualReason {
    /// Gas-like or execution fee edge outside motif semantics.
    GasLikeFee,
    /// Router transit edge intentionally left outside a user-facing motif.
    InternalRouterTransit,
    /// Edge adjacent to approval-style non-value intent.
    ApprovalAdjacent,
    /// Edge excluded because origin provenance was uncertain.
    OriginUncertainExcluded,
    /// Balance-diff evidence contradicted the traced movement.
    BalanceDiffConflict,
    /// Known self-transfer preserved as unclassifiable.
    KnownUnclassifiableSelfTransfer,
    /// Side cost exists but cannot be priced at this layer.
    SideCostUnpriced,
    /// Counterparty common ownership cannot be proven.
    CounterpartyOwnershipUnproven,
    /// Edge was traced but no detector claimed it.
    UnknownButTraced,
}

/// A detector's claim about one edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageClaim {
    /// Claimed edge.
    pub edge_id: EdgeId,
    /// Coverage claim kind.
    pub kind: CoverageClaimKind,
    /// Motif making the claim.
    pub motif_id: MotifId,
}

/// Coverage claim semantics for one edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageClaimKind {
    /// Edge is exclusively consumed by the motif.
    Exclusive,
    /// Edge is shared with an envelope parent motif.
    EnvelopeShared {
        /// Parent envelope motif id.
        parent_motif_id: MotifId,
    },
    /// Edge is a typed residual.
    Residual {
        /// Reason this edge remains residual.
        reason: ResidualReason,
    },
}
