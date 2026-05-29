//! Canonical L5 intent types.

use alloy_primitives::Address;
use serde::{Deserialize, Serialize};

use crate::l3_structure::ScopeId;
use crate::l4_meaning::{ClaimConfidence, MotifId};

/// Stable identifier assigned to an intent within an L5 analysis.
pub type IntentId = u32;

/// Transaction-level composition result produced by the L5 grammar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    /// Deterministic intent id.
    pub id: IntentId,
    /// Intent label produced by the first matching grammar rule.
    pub kind: IntentKind,
    /// Proof status for the composed primary motifs.
    pub status: IntentStatus,
    /// Confidence derived from the intent status.
    pub confidence: ClaimConfidence,
    /// Motifs that define the intent.
    pub primary_motifs: Vec<MotifId>,
    /// Motifs that contextualize the intent without defining it.
    pub secondary_motifs: Vec<MotifId>,
    /// Economic actor, when attributable.
    pub actor: Option<Address>,
    /// Scope this intent belongs to.
    pub scope_id: ScopeId,
    /// Grammar and classifier provenance.
    pub provenance: IntentProvenance,
}

/// Canonical top-level intent labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum IntentKind {
    BridgeDeposit,
    // Movement-only
    SimpleTransfer,
    BatchTransfer,
    NativeWrapOnly,
    NativeUnwrapOnly,
    // Trading
    Swap,
    AggregatedSwap,
    StructuralExchangeOnly,
    CyclicExchange,
    // DeFi positions
    LiquidityProvision,
    LiquidityRemoval,
    LendingDeposit,
    LendingWithdraw,
    Borrow,
    Repay,
    Liquidation,
    // Combined
    LeveragedPositionOpen,
    LeveragedPositionClose,
    LiquidationArbitrage,
    Arbitrage,
    // Approvals
    ApprovalOnly,
    ApprovalAndAction,
    // Bridge
    BridgeOutLocal,
    BridgeInLocal,
    // NFT
    NftPurchase,
    NftSale,
    NftTransfer,

    LoanRefinanced,
    // Catch-alls
    Batch,
    UnknownComplexFlow,
    TransactionReverted,
}

/// Proof status for a composed transaction-level intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum IntentStatus {
    /// Every primary motif is proven by registry/protocol evidence.
    Proven,
    /// Primary motifs include structural or candidate evidence.
    PartiallyProven,
    /// Grammar matched but a required motif was refused.
    Refused,
    /// Grammar is inapplicable for this transaction shape.
    Unsupported,
    /// No grammar matched even though the ledger and motifs are present.
    UnknownComplex,
}

/// Version provenance for the L5 grammar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentProvenance {
    /// L5 grammar version. Starts at 1.
    pub grammar_version: u32,
    /// Artifact classifier version passed by the orchestrator.
    pub classifier_version: u32,
}
