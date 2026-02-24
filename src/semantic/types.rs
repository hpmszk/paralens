//! Layer 6A — Semantic strategy types (label-free, flow + primitives only).

use std::collections::HashMap;

use alloy_primitives::Address;

use crate::engine::{AssetId, PrimitiveKind};

/// Behavioral classification inferred from primitive pattern + flow (Layer 6A, label-free).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    pub semantic_strategy: Option<SemanticStrategy>,
    /// All flow addresses except initiator, sorted.
    pub counterparty_addresses: Vec<Address>,
    /// Economic summary (capital cycle, value conserved, conversion paths, roles, etc.).
    pub economic_summary: EconomicSummary,
    /// Economic causal narrative (strategy dimensions, route, profit).
    pub economic_narrative: super::narrative_types::EconomicNarrative,
}
