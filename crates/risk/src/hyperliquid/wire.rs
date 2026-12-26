//! The subset of Hyperliquid's `info` responses this crate reads. Unknown
//! fields are ignored; amounts are decimal strings on the wire.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// `{"type": "meta", "dex": …}`: the markets of one perpetuals exchange.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub universe: Vec<Market>,
    pub margin_tables: Vec<(u32, WireMarginTable)>,
    /// Index of the token that margins every market here (0 is USDC).
    #[serde(default)]
    pub collateral_token: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Market {
    pub name: String,
    pub max_leverage: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_table_id: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_delisted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireMarginTable {
    pub margin_tiers: Vec<WireTier>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTier {
    pub lower_bound: Decimal,
    pub max_leverage: u32,
}

/// `{"type": "clearinghouseState", "user": …, "dex": …}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearinghouseState {
    pub cross_margin_summary: MarginSummary,
    pub cross_maintenance_margin_used: Decimal,
    pub asset_positions: Vec<AssetPosition>,
    pub time: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarginSummary {
    pub account_value: Decimal,
    /// Cash: account value less the signed value of the positions.
    pub total_raw_usd: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetPosition {
    pub position: WirePosition,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePosition {
    pub coin: String,
    pub szi: Decimal,
    pub position_value: Decimal,
    pub liquidation_px: Option<Decimal>,
    pub max_leverage: u32,
    pub leverage: Leverage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leverage {
    #[serde(rename = "type")]
    pub kind: LeverageKind,
    /// Isolated positions only: the position's own cash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_usd: Option<Decimal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeverageKind {
    Cross,
    Isolated,
}

/// `{"type": "spotClearinghouseState", "user": …}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotState {
    pub balances: Vec<SpotBalance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_to_available_after_maintenance: Option<Vec<(u32, Decimal)>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotBalance {
    pub coin: String,
    /// Absent for outcome tokens, which are never collateral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<u32>,
    pub total: Decimal,
}

/// `{"type": "userAbstraction", "user": …}`: how an account's collateral is
/// shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccountMode {
    /// Each exchange's cross positions share that exchange's own balance.
    #[serde(alias = "disabled")]
    Default,
    /// One balance per collateral token backs every exchange margined in it.
    UnifiedAccount,
    /// Spot assets also count as collateral, at a loan-to-value ratio.
    PortfolioMargin,
    /// Anything this crate has not been shown to handle.
    #[serde(other)]
    Unknown,
}

/// One account, as read at one moment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountCapture {
    /// An address, or an opaque label in a published sample.
    pub id: String,
    pub mode: AccountMode,
    /// By exchange name; the main one is `""`.
    pub perp: BTreeMap<String, ClearinghouseState>,
    #[serde(default)]
    pub spot: SpotState,
}

/// A set of accounts with the market rules they were read under.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capture {
    pub taken_at_ms: u64,
    pub exchanges: BTreeMap<String, Meta>,
    pub accounts: Vec<AccountCapture>,
}
