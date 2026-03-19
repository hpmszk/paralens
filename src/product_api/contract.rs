//! Product API contract types: strict enums and tier-specific detail structs.

use serde::Serialize;

// ---------------------------------------------------------------------------
// Strict enums (non-negotiable, no variation)
// ---------------------------------------------------------------------------

/// Primary product label — what the user sees first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TxType {
    Transfer,
    Swap,
    Bridge,
    Stake,
    Unstake,
    Borrow,
    Repay,
    AddLiquidity,
    RemoveLiquidity,
    Mint,
    Burn,
    Claim,
    Approve,
    Strategy,
}

/// User-facing intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Send,
    Receive,
    Swap,
    Bridge,
    Deposit,
    Withdraw,
    Stake,
    Unstake,
    Borrow,
    Repay,
    AddLiquidity,
    RemoveLiquidity,
    Mint,
    Burn,
    Claim,
    Approve,
    ManagePosition,
    Unknown,
}

/// Confidence tier for intent/strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceTier {
    Low,
    Medium,
    High,
}

/// Source of intent inference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentSource {
    User,
    ContractInferred,
}

/// Entity type for counterparties and protocol actors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityType {
    UserWallet,
    Contract,
    Dex,
    Aggregator,
    Lending,
    Bridge,
    Staking,
    Cex,
    NftMarket,
    Token,
    Unknown,
}

/// Failure reason for reverted transactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    ExecutionReverted,
    OutOfGas,
    Dropped,
    Unknown,
}

/// Valuation confidence for value breakdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValuationConfidence {
    Low,
    Medium,
    High,
}

// ---------------------------------------------------------------------------
// Value breakdown (explicit, auditable)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ValueComponents {
    pub asset_flow_usd: f64,
    pub gas_usd: f64,
    pub protocol_fees_usd: f64,
    pub other_fees_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ValueBreakdown {
    pub net_usd: f64,
    pub components: ValueComponents,
    pub valuation_confidence: ValuationConfidence,
}

// ---------------------------------------------------------------------------
// Entity and counterparty
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entity {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(rename = "type")]
    pub entity_type: EntityType,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Counterparty {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(rename = "type")]
    pub entity_type: EntityType,
}

// ---------------------------------------------------------------------------
// Asset reference (symbol + address + decimals)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AssetRef {
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub decimals: u8,
}

// ---------------------------------------------------------------------------
// Tier 1 — Simple (transfer, wrap, unwrap)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier1Transfer {
    pub from: String,
    pub to: String,
    pub asset: AssetRef,
    pub amount: String,
    pub usd_value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier1NetEffect {
    pub direction: String, // "inflow" | "outflow"
    pub net_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier1Details {
    pub transfer: Tier1Transfer,
    pub net_effect: Tier1NetEffect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<Counterparty>,
}

// ---------------------------------------------------------------------------
// Tier 2 — Basic DeFi (single venue, single action)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2Protocol {
    pub name: String,
    pub address: String,
    pub category: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2AssetLeg {
    pub asset: AssetRef,
    pub amount: String,
    pub usd_value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2Pricing {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slippage_bps: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2Costs {
    pub gas_usd: f64,
    pub protocol_fees_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2Result {
    pub net_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2Details {
    pub protocol: Tier2Protocol,
    pub action: String, // "swap" | "stake" | "borrow" | "repay" | "add_liquidity" | "remove_liquidity"
    pub assets: Tier2Assets,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing: Option<Tier2Pricing>,
    pub costs: Tier2Costs,
    pub result: Tier2Result,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier2Assets {
    #[serde(rename = "in")]
    pub in_leg: Tier2AssetLeg,
    #[serde(rename = "out")]
    pub out_leg: Tier2AssetLeg,
}

// ---------------------------------------------------------------------------
// Tier 3 — Multi-step (aggregators, multi-hop)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tier3Hop {
    pub venue: String,
    #[serde(rename = "in")]
    pub in_asset: String,
    #[serde(rename = "out")]
    pub out_asset: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier3Route {
    pub hops: Vec<Tier3Hop>,
    pub hop_count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier3Details {
    pub protocol: Tier2Protocol,
    pub action: String,
    pub route: Tier3Route,
    pub assets: Tier2Assets,
    pub costs: Tier2Costs,
    pub result: Tier2Result,
}

// ---------------------------------------------------------------------------
// Tier 4 — Strategy (arb, flashloan, loops)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4Strategy {
    pub label: String,  // "arbitrage" | "liquidation" | "flashloan_arbitrage" | etc.
    pub status: String, // "executed" | "attempted_failed" | "inconclusive"
    pub confidence: ConfidenceTier,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4Funding {
    #[serde(rename = "type")]
    pub funding_type: String,
    pub atomic_closure: bool,
    pub capital_deployed_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4Primitive {
    #[serde(rename = "type")]
    pub primitive_type: String,
    pub protocol: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4ProfitByAsset {
    pub asset: String,
    pub usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4Pnl {
    pub net_usd: f64,
    pub execution_pnl_usd: f64,
    pub gas_usd: f64,
    pub fees_usd: f64,
    pub profit_by_asset_usd: Vec<Tier4ProfitByAsset>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4Roi {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi_decimal: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi_usd_per_usd_capital: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tier4Details {
    pub strategy: Tier4Strategy,
    pub funding: Tier4Funding,
    pub route: Tier3Route,
    pub primitives: Vec<Tier4Primitive>,
    pub pnl: Tier4Pnl,
    pub roi: Tier4Roi,
}

// ---------------------------------------------------------------------------
// Warnings
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
}

// ---------------------------------------------------------------------------
// Failure (for reverted txs)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FailureInfo {
    pub reason: FailureReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas_spent_usd: Option<f64>,
}

// ---------------------------------------------------------------------------
// Tx metadata (chain, hash, status, timestamps)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TxMeta {
    pub chain: String,
    pub hash: String,
    pub status: String, // "success" | "failed"
    pub block_number: u64,
    pub timestamp: u64,
    pub timestamp_iso: String,
    pub initiator: String,
}

// ---------------------------------------------------------------------------
// Product tier enum (1–4)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProductTier {
    Tier1,
    Tier2,
    Tier3,
    Tier4,
}

// ---------------------------------------------------------------------------
// Tier details enum (exact field set per tier)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "tier", rename_all = "snake_case")]
pub enum TierDetails {
    Tier1(Tier1Details),
    Tier2(Tier2Details),
    Tier3(Tier3Details),
    Tier4(Tier4Details),
}

// ---------------------------------------------------------------------------
// Root product response envelope
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProductTxResponse {
    pub version: String,
    pub tx: TxMeta,
    pub complexity_tier: u8, // 1–4
    #[serde(rename = "type")]
    pub tx_type: TxType,
    pub intent: Intent,
    pub intent_confidence: ConfidenceTier,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent_source: Option<IntentSource>,
    pub summary: String,
    pub value: ValueBreakdown,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    pub entities: Vec<Entity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureInfo>,
    pub details: TierDetails,
}
