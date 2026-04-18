//! Layer 7 — Valuation & PnL output types.

use crate::engine::AssetId;
use alloy_primitives::I256;

/// Per-asset valuation method: *how* the price was determined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValuationMethod {
    StableCoinPeg,
    DirectOracle,
    DexTwap,
    WrappedParity,
    DerivedFromPair,
    /// Sum of deposited assets at deposit time — historical cost basis, not fair value (IL + fee accrual).
    HistoricalCostBasisAtDeposit,
    IlliquidEstimate,
    Unpriced,
}

/// Per-asset price data source: *where* the price came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PriceSource {
    ChainlinkFeed,
    UniswapV3Twap,
    UniswapV2Reserves,
    StablePeg,
    WrappedParity,
    Derived,
    LpDecomposition,
    None,
}

/// Qualitative confidence tier derived from the quantitative score.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConfidenceTier {
    /// score >= 0.8
    High,
    /// score >= 0.5
    Medium,
    /// score > 0.0
    Low,
    /// score == 0.0 (unpriced)
    None,
}

/// Quantitative valuation confidence for a `TransactionPnL`.
/// `score` is computed from per-asset confidences; `tier` is derived from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValuationConfidence {
    pub score: f64,
    pub tier: ConfidenceTier,
}

impl ValuationConfidence {
    pub fn from_score(score: f64) -> Self {
        let tier = if score >= 0.8 {
            ConfidenceTier::High
        } else if score >= 0.5 {
            ConfidenceTier::Medium
        } else if score > 0.0 {
            ConfidenceTier::Low
        } else {
            ConfidenceTier::None
        };
        Self { score, tier }
    }
}

/// Per-asset breakdown within a transaction PnL.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetPnL {
    pub asset: AssetId,
    pub net_amount: I256,
    pub decimals: u8,
    pub price_used: f64,
    pub usd_value: f64,
    pub valuation_method: ValuationMethod,
    pub price_source: PriceSource,
    pub confidence: f64,
}

/// Intermediate result from strategy-specific PnL rules.
#[derive(Clone, Debug, PartialEq)]
pub struct StrategyPnLResult {
    /// Strategy-scoped USD net after applying gas (and flash fees when applicable) per L7 rules.
    pub strategy_net_after_costs_usd: f64,
    /// Surplus interpretable without portfolio cost basis (closed-cycle arb, liquidation, etc.).
    /// `None` for swaps, borrows, LP add/remove as position changes, and other non-atomic-profit cases.
    pub atomic_profit_usd: Option<f64>,
    pub unrealized_pnl_usd: f64,
    pub contains_open_exposure: bool,
    pub contains_new_debt: bool,
}

/// Top-level Layer 7 output for a single transaction.
#[derive(Clone, Debug, PartialEq)]
pub struct TransactionPnL {
    pub block_number: u64,
    pub block_timestamp: u64,

    /// Pure accounting delta: sum of all per-asset USD net changes for the PnL actor (token flows;
    /// gas is tracked separately in `gas_cost_usd`).
    pub net_balance_change_usd: f64,

    /// Strategy-scoped USD net after gas and (when applicable) flash-loan fees, per [`crate::pnl::strategy_rules`].
    /// This is **not** portfolio “realized P&L” (cost basis); use `atomic_profit_usd` for profit-without-basis.
    pub strategy_net_after_costs_usd: f64,
    /// When `Some`, USD surplus from an atomic / closed economic interpretation (arb, liquidation, …).
    pub atomic_profit_usd: Option<f64>,
    /// Execution-space PnL derived from exchange edges (value_out - value_in).
    pub execution_pnl_usd: f64,
    /// Mark-to-market of newly opened exposure (0.0 at single-tx level).
    pub unrealized_pnl_usd: f64,
    /// Max per-edge input value used as execution capital basis for cycle ROI.
    pub execution_capital_deployed_usd: f64,
    /// True when route forms a closed cycle on the same start/end asset.
    pub is_closed_cycle: bool,

    pub gas_cost_usd: f64,
    pub flash_loan_fees_usd: f64,
    /// Native ETH transferred to the block fee recipient (priced at block), e.g. direct proposer payment.
    pub proposer_payment_usd: f64,

    pub per_asset_net: Vec<AssetPnL>,

    pub contains_open_exposure: bool,
    pub contains_new_debt: bool,
    pub valuation_confidence: ValuationConfidence,

    /// Structured warnings from the valuation layer.  Surfaced as risk flags in
    /// derived metrics and the API response.  Examples:
    /// - "execution_pnl_capped": raw execution PnL was sanity-clamped
    /// - "fee_on_transfer_suspected": conservation warnings suggest token taxes
    /// - "low_liquidity_token": at least one priced asset used a sub-0.5 confidence source
    pub valuation_warnings: Vec<String>,

    /// Net USD flow attributed to the PnL actor. Mirrors `net_balance_change_usd` but is kept
    /// distinct from `strategy_net_after_costs_usd` so consumers can reason about inventory movement vs strategy net.
    pub net_flow_usd: f64,

    /// Portion of `net_flow_usd` coming from reasonably valued, high-confidence assets.
    pub trusted_flow_usd: f64,
    /// Portion of `net_flow_usd` coming from low-confidence or obviously insane valuations.
    pub untrusted_flow_usd: f64,
}

impl From<&TransactionPnL> for crate::semantic::L7Hints {
    fn from(p: &TransactionPnL) -> Self {
        crate::semantic::L7Hints {
            asset_prices: p
                .per_asset_net
                .iter()
                .filter(|a| a.price_used > 0.0)
                .map(|a| (a.asset, (a.price_used, a.decimals)))
                .collect(),
        }
    }
}
