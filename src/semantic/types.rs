//! Layer 6A — Semantic strategy types (label-free, flow + primitives only).

use std::collections::HashMap;

use alloy_primitives::Address;
use serde::Serialize;

use crate::engine::{AssetId, ExecutionGraphMetadata, PrimitiveKind};
use crate::stratergy_topology::StrategyClassification;

/// Canonical user intent (coarse “what was this tx trying to do?”), computed once at L6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Transfer,
    Swap,
    Bridge,
    ProvideLiquidity,
    WithdrawLiquidity,
    Borrow,
    Repay,
    ManagePosition,
    Extract,
    Unknown,
}

/// Optional Layer 7 facts that Layer 6 may use **without** importing [`crate::pnl::types::TransactionPnL`].
///
/// Built from PnL output at pipeline boundaries (`From<&TransactionPnL>` in the `pnl` crate).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct L7Hints {
    /// Per-asset USD price (whole token) and decimals from L7 valuation (`price_used` / `decimals`).
    pub asset_prices: HashMap<AssetId, (f64, u8)>,
}

/// Behavioral **strategy (intent)** axis inferred from primitive pattern + flow (Layer 6A).
///
/// This is the user-facing “what was this transaction trying to do?” dimension in the
/// `(strategy, funding, outcome)` model:
///
/// - Strategy (intent): `SemanticStrategy` (L6 scorer) + economic narrative (route/profit) describe
///   the behavioral and structural pattern (Arbitrage, Liquidation, FlashLoanArbitrage, etc.).
/// - Funding (mechanism): `FundingStrategy` + `EconomicMeta.capital_source` describe how capital
///   was sourced (Flash, Own, Mixed) and whether it was borrowed.
/// - Outcome (result): economic outcome is expressed at L7/L8 via PnL (`TransactionPnL`) and
///   derived metrics (see `pnl::derived::DerivedMetrics` and the ExecutionResult-style outcome).
///
/// This file owns only the **strategy/intent axis**; funding and outcome live in
/// `semantic::narrative_types`, `semantic::EconomicMeta`, `stratergy_topology::OutcomeKind`,
/// and L7/L8 PnL/derived types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SemanticStrategy {
    SpotTrade,
    LiquidityProvision,
    LiquidityRemoval,
    Borrow,
    Repay,
    LeverageLoop,
    /// One-sided outflow (initiator net negative, SingleAssetOutflow).
    OneSidedOutflow,
    Arbitrage,
    Liquidation,
    Wrap,
    Unwrap,
    /// Flash loan used to liquidate: Mint + Exchange + repayment (Burn); initiator profits.
    FlashLoanLiquidation,
    /// Flash loan + ≥2 Exchange + same asset minted and repaid; initiator net ≈ 0.
    FlashLoanArbitrage,
    /// Flash loan used to open leveraged position (Mint + borrow-like flow).
    FlashLoanLeverage,
}

impl std::fmt::Display for SemanticStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

/// How the economic actor boundary was inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserBoundaryDerivationKind {
    SignerIsActor,
    DelegatedActor,
    ConductorFallback,
}

/// Source of authority for final semantic strategy label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LabelSource {
    Scorer,
    EconomicState,
    ScorerFallback,
}

/// Agreement status between scorer-derived and economic-state-derived labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LabelAgreement {
    Match,
    Conflict,
    StateOnly,
    ScorerOnly,
    Neither,
}

/// Structural role of a counterparty address (no registry; from flow + mints/burns only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CounterpartyRole {
    /// Net zero across all assets — relay or router.
    Relay,
    /// Only positive net — passive recipient.
    Recipient,
    /// Only negative net — source of value.
    Source,
    /// Involved in Mint or Burn primitive — token contract (mint/burn).
    TokenContract,
    /// Mixed positive and negative nets — capital transformer.
    Transformer,
    /// Block proposer / fee recipient with positive native ETH inflow (e.g. MEV payment).
    BlockProposer,
    /// Protocol / pool fee treasury: only inflow on swap-correlated assets, not an Exchange hub.
    ProtocolFee,
}

// ---------------------------------------------------------------------------
// SCORE v2 — Economic meta-layer
// ---------------------------------------------------------------------------

/// Capital funding architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CapitalSourceKind {
    Flash,
    Own,
    Mixed,
}

impl CapitalSourceKind {
    /// Stable API / analytics snake_case label (not `Debug`).
    pub const fn as_api_snake_case(self) -> &'static str {
        match self {
            Self::Flash => "flash",
            Self::Own => "own",
            Self::Mixed => "mixed",
        }
    }
}

/// Debt lifecycle within the transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DebtLifecycle {
    None,
    Opened,
    Closed,
    OpenedAndClosed,
}

/// Market interaction level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarketInteraction {
    None,
    SingleVenue,
    MultiVenue,
}

/// Liquidity interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LiquidityInteraction {
    None,
    Provision,
    Removal,
}

/// Economic meta-layer per SCORE v2 Section 6: summarizes the economic architecture
/// of a transaction independent of which strategy won.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EconomicMeta {
    pub capital_source: CapitalSourceKind,
    pub debt_lifecycle: DebtLifecycle,
    pub market_interaction: MarketInteraction,
    pub liquidity_interaction: LiquidityInteraction,
}

/// Economic summary (registry-free): capital cycle, value conservation, conversion paths, roles.
#[derive(Clone, Debug, Default)]
pub struct EconomicSummary {
    /// True when initiator has round-trip same asset and net ≈ 0.
    pub capital_cycle: bool,
    /// Assets involved in the cycle (from RoundTripSameAsset + initiator deltas).
    pub cycle_assets: Vec<AssetId>,
    /// True when flow has no conservation warnings (sum net per asset = 0).
    pub value_conserved: bool,
    /// Coarse asset conversion pairs (e.g. ETH→WETH from Mint, A↔B from Exchange).
    pub asset_conversion_paths: Vec<(AssetId, AssetId)>,
    /// When strategy is OneSidedOutflow and a Mint exists: (initiator outflow asset, minted asset).
    pub asset_transformation: Option<(AssetId, AssetId)>,
    /// When derivable: address that is only net positive (e.g. final recipient of wrapped asset).
    pub primary_recipient: Option<Address>,
    /// Per-address structural role (excluding initiator).
    pub counterparty_roles: Vec<(Address, CounterpartyRole)>,
    /// Initiator net delta per asset (economic signal; not generic debt).
    pub initiator_net_delta: HashMap<AssetId, alloy_primitives::I256>,
    /// Supply change per asset: + for mint, − for burn. Only set when transfers are provided.
    pub supply_changes: HashMap<AssetId, alloy_primitives::I256>,
}

/// Layer 6A output: primary primitive, initiator, optional strategy, economic summary, and causal narrative.
#[derive(Clone, Debug)]
pub struct SemanticClassification {
    pub primitive: PrimitiveKind,
    pub initiator: Address,
    /// Effective actor used by semantic scoring and invariants.
    pub effective_initiator: Address,
    /// User boundary actor used to attribute delegated routing behavior.
    pub user_boundary_address: Address,
    /// Confidence score for [`Self::user_boundary_address`] in [0, 1].
    pub user_boundary_confidence: f64,
    /// Derivation source for user boundary inference.
    pub user_boundary_derivation: UserBoundaryDerivationKind,
    pub semantic_strategy: Option<SemanticStrategy>,
    /// Layer 5 structural profile used to gate scorer competition.
    pub structural_profile: StrategyClassification,
    /// Execution graph metadata from transfer topology.
    pub execution_graph: ExecutionGraphMetadata,
    /// SCORE v2: full scoring result with all activated strategies and composite detection.
    pub strategy_result: super::scorer::StrategyResult,
    /// Confidence tier for the selected strategy decision.
    pub decision_confidence: super::scorer::ClassificationConfidence,
    /// True when no primary strategy is emitted due to ambiguity.
    pub decision_ambiguous: bool,
    /// Machine-readable reason codes for ambiguity.
    pub decision_ambiguity_reasons: Vec<&'static str>,
    /// SCORE v2: economic architecture meta-layer.
    pub economic_meta: EconomicMeta,
    /// All flow addresses except initiator, sorted.
    pub counterparty_addresses: Vec<Address>,
    /// Economic summary (capital cycle, value conserved, conversion paths, roles, etc.).
    pub economic_summary: EconomicSummary,
    /// Economic causal narrative (strategy dimensions, route, profit).
    pub economic_narrative: super::narrative_types::EconomicNarrative,
    /// Block fee recipient when joined from HyperSync header (MEV / proposer attribution).
    pub block_miner: Option<Address>,
    /// Final canonical intent (L6); not re-derived in decision/API.
    pub intent: Intent,
    /// Confidence for [`Self::intent`] in \[0, 1\], from scorer tier and ambiguity.
    pub intent_confidence: f64,
    /// Authority source for `semantic_strategy`.
    pub label_source: LabelSource,
    /// State/scorer agreement snapshot for observability.
    pub state_score_agreement: LabelAgreement,
    /// Economic-state candidate strategy (shadow/telemetry).
    pub economic_state_strategy: Option<SemanticStrategy>,
    /// Scorer candidate strategy before arbitration (shadow/telemetry).
    pub scorer_strategy: Option<SemanticStrategy>,
    /// Economic-state confidence used by arbitration.
    pub economic_state_confidence: f64,
    /// Machine-readable reasons describing arbitration/authority conflicts.
    pub arbitration_reason_codes: Vec<String>,
    /// Canonical actor attribution (roles, scoring actor, profit actor, fee sinks).
    pub tx_roles: crate::actor::TransactionRoles,
}
