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

/// Hierarchical v2 composition that preserves multiple semantic fragments and
/// a v1-compatible projection for existing callers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentComposition {
    pub id: IntentId,
    pub fragments: Vec<IntentFragment>,
    pub projected_intent: Intent,
    pub provenance: IntentProvenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentFragment {
    pub id: IntentId,
    pub kind: IntentKind,
    pub status: IntentStatus,
    pub confidence: ClaimConfidence,
    pub primary_motifs: Vec<MotifId>,
    pub secondary_motifs: Vec<MotifId>,
    pub actor: Option<Address>,
    pub scope_id: ScopeId,
}

/// Canonical top-level intent labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum IntentKind {
    BridgeDeposit,
    // Movement-only
    NonEconomic,
    ContractDeployment,
    /// A method call that drove substantial contract activity (touched multiple
    /// venues/pools) but produced no classifiable value outcome for the signer —
    /// e.g. a probe/seed/harvest over many pools that nets only dust, or a setup
    /// call in an attacker/MEV campaign. Distinct from `NonEconomic` (nothing
    /// happened) and `UnknownComplexFlow` (a complex *value* flow we can't name).
    ContractInteraction,
    SimpleTransfer,
    BatchTransfer,
    NativeWrapOnly,
    NativeUnwrapOnly,
    // Trading
    Swap,
    AggregatedSwap,
    StructuralExchangeOnly,
    CyclicExchange,
    /// An on-chain limit/intent order placed on a DEX (e.g. CoW Protocol EthFlow):
    /// the actor escrows an asset to be settled off-chain by a solver in a later
    /// block. No swap executes in this transaction.
    DexLimitOrderPlacement,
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
    AtomicArbitrage,
    FlashFundedArbitrage,
    /// An MEV bundle combining a liquidation with two or more independent
    /// trading strategies (arbitrage routes / directional swaps).
    MevBundle,
    /// A contract sweeping its native/wrapped balance out to its owner (e.g. an
    /// MEV bot or treasury contract unwrapping WETH and forwarding ETH), as
    /// opposed to a user unwrapping their own balance.
    TreasurySweep,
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
    /// Registry rule that produced this intent, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_rule: Option<String>,
    /// Version of the matched rule, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_version: Option<u32>,
    /// True when the intent's status rests on structural closure of at least one
    /// primary motif rather than a registry-named protocol event. This is a
    /// provenance distinction ("we proved the shape, not the protocol name") and
    /// deliberately does NOT lower `confidence`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub structural_proof: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}
