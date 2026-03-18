//! Layer 7 — Valuation & PnL engine.
//!
//! Optional, async layer that takes L0–L6 outputs plus on-chain price data
//! and produces `TransactionPnL`.  Never mutates lower-layer outputs.
//!
//! ## Price time alignment risk
//!
//! All pricing uses `price_at_block(asset, block_number)` where `block_number` is the tx's block.
//! DEX pricing uses `eth_call(..., block_number)` which returns state **after** block N is applied
//! (post-block state). So we price at **post-trade** state. For an arb that corrects a mispricing,
//! we value tokens at the price **after** the arb moved the market — which can understate profit.
//!
//! **Policy decision:** Use a **reference_price baseline** (Chainlink, TWAP, or previous-block mid)
//! and compute **price improvement vs reference** for both arb profit attribution and execution
//! quality. See roadmap Phase 3.

pub mod derived;
pub mod execution_pricing;
pub mod price;
pub mod types;
pub mod execution_quality;

mod flash_fees;
pub mod gas;
mod invariants;
mod lp_valuation;
mod strategy_rules;
pub mod balance_simulation;

pub use gas::u256_to_f64_18dec;
pub use invariants::{check_invariants, InvariantViolation};
pub use price::{
    LayeredPriceResolver, PoolDepthProvider, PriceError, PriceProvider, PriceQuote,
};
pub use derived::{compute_derived, ComplexityTier, DerivedMetrics, ProfitAsset};
pub use execution_quality::{
    compute_execution_quality, compute_execution_quality_async, ExecutionQuality,
};
pub use balance_simulation::{simulate_peak_capital_at_risk, CapitalAtRisk};
pub use types::{
    AssetPnL, ConfidenceTier, PriceSource, StrategyPnLResult, TransactionPnL, ValuationConfidence,
    ValuationMethod,
};

use alloy_primitives::I256;

use crate::engine::{AssetId, FlowState, GasAccounting, Primitive};
use crate::semantic::SemanticClassification;

/// Compute Layer 7 PnL for a single transaction.
///
/// Inputs:
/// - `block_number`:     block the tx was included in
/// - `flow`:             L3 flow state (per-address-asset gross/net)
/// - `primitives`:       L4 primitives (Mint, Burn, Exchange, …)
/// - `semantic`:         L6 semantic classification
/// - `gas`:              gas accounting metadata
/// - `price_provider`:   async price resolver (e.g. `LayeredPriceResolver`)
///
/// Produces `TransactionPnL` with realized/unrealized PnL, gas USD,
/// per-asset breakdown, and invariant warnings.
pub async fn compute_pnl(
    block_number: u64,
    _flow: &FlowState,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    gas_accounting: &GasAccounting,
    price_provider: &dyn PriceProvider,
) -> TransactionPnL {
    let initiator = semantic.initiator;
    let strategy = semantic.semantic_strategy;
    let initiator_net_delta = &semantic.economic_summary.initiator_net_delta;

    // ---------------------------------------------------------------
    // 1. Resolve ETH/USD + block timestamp (single call, reused for gas).
    // ---------------------------------------------------------------
    let (eth_price_usd, block_timestamp) = match price_provider
        .price_at_block(&AssetId::NativeEth, block_number)
        .await
    {
        Ok(q) => (q.price_usd, q.block_timestamp),
        Err(e) => {
            log::warn!("L7: ETH/USD unavailable at block {block_number}: {e}");
            (0.0, 0)
        }
    };

    // ---------------------------------------------------------------
    // 2. Gas cost in USD.
    // ---------------------------------------------------------------
    let gas_cost_usd = gas::u256_to_f64_18dec(gas_accounting.total_cost()) * eth_price_usd;

    // ---------------------------------------------------------------
    // 3. Price each asset in initiator_net_delta.
    // ---------------------------------------------------------------
    let mut per_asset_net: Vec<AssetPnL> = Vec::new();

    for (&asset, &net_amount) in initiator_net_delta {
        // Skip LP burn tokens for LiquidityRemoval.
        if lp_valuation::is_lp_burn(strategy, &asset, initiator_net_delta, primitives) {
            continue;
        }

        let (price_used, usd_value, method, source, confidence, decimals) =
            match price_provider.price_at_block(&asset, block_number).await {
                Ok(q) => {
                    let amt_f64 = i256_to_f64_decimals(net_amount, q.decimals);
                    let usd = amt_f64 * q.price_usd;
                    (
                        q.price_usd,
                        usd,
                        q.method,
                        q.source,
                        q.confidence,
                        q.decimals,
                    )
                }
                Err(e) => {
                    log::debug!("L7: pricing failed for {:?}: {e}", asset);
                    (
                        0.0,
                        0.0,
                        ValuationMethod::Unpriced,
                        PriceSource::None,
                        0.0,
                        0,
                    )
                }
            };

        per_asset_net.push(AssetPnL {
            asset,
            net_amount,
            decimals,
            price_used,
            usd_value,
            valuation_method: method,
            price_source: source,
            confidence,
        });
    }

    // ---------------------------------------------------------------
    // 4. LP token valuation (LiquidityProvision).
    // ---------------------------------------------------------------
    if let Some(lp_pnl) = lp_valuation::value_lp_mint(
        strategy,
        initiator,
        initiator_net_delta,
        &per_asset_net,
        primitives,
        block_number,
        block_timestamp,
    )
    .await
    {
        // Replace the Unpriced entry for this LP token if it exists.
        if let Some(existing) = per_asset_net.iter_mut().find(|a| a.asset == lp_pnl.asset) {
            *existing = lp_pnl;
        } else {
            per_asset_net.push(lp_pnl);
        }
    }

    // ---------------------------------------------------------------
    // 5. Flash loan fees in USD.
    // ---------------------------------------------------------------
    let flash_loan_fees_usd =
        flash_fees::flash_loan_fees_usd(&semantic.economic_narrative, price_provider, block_number)
            .await
            .unwrap_or(0.0);

    // ---------------------------------------------------------------
    // 6. Net balance change in USD.
    // ---------------------------------------------------------------
    let net_balance_change_usd: f64 = per_asset_net.iter().map(|a| a.usd_value).sum();

    // ---------------------------------------------------------------
    // 7. Strategy-specific PnL rules.
    // ---------------------------------------------------------------
    let strategy_result = strategy_rules::apply_strategy_rules(
        strategy,
        &semantic.economic_meta,
        &per_asset_net,
        net_balance_change_usd,
        gas_cost_usd,
        flash_loan_fees_usd,
    );

    // ---------------------------------------------------------------
    // 8. Aggregate valuation confidence.
    // ---------------------------------------------------------------
    let valuation_confidence = aggregate_confidence(&per_asset_net);

    // ---------------------------------------------------------------
    // 9. Assemble TransactionPnL.
    // ---------------------------------------------------------------
    let pnl = TransactionPnL {
        block_number,
        block_timestamp,
        net_balance_change_usd,
        realized_pnl_usd: strategy_result.realized_pnl_usd,
        unrealized_pnl_usd: strategy_result.unrealized_pnl_usd,
        gas_cost_usd,
        flash_loan_fees_usd,
        per_asset_net,
        contains_open_exposure: strategy_result.contains_open_exposure,
        contains_new_debt: strategy_result.contains_new_debt,
        valuation_confidence,
    };

    // ---------------------------------------------------------------
    // 10. Invariant checks (log warnings, never panic).
    // ---------------------------------------------------------------
    let violations = check_invariants(&pnl, strategy);
    for v in &violations {
        log::warn!("L7 invariant violation [{}]: {}", v.rule, v.details);
    }

    pnl
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Aggregate confidence: minimum of all priced-asset confidences.
/// If all unpriced, confidence = 0.
fn aggregate_confidence(assets: &[AssetPnL]) -> ValuationConfidence {
    let priced: Vec<f64> = assets
        .iter()
        .filter(|a| a.valuation_method != ValuationMethod::Unpriced)
        .map(|a| a.confidence)
        .collect();

    if priced.is_empty() {
        return ValuationConfidence::from_score(0.0);
    }

    let min_conf = priced.iter().cloned().fold(f64::INFINITY, f64::min);
    ValuationConfidence::from_score(min_conf)
}

/// Convert I256 raw amount to f64, dividing by 10^decimals.
fn i256_to_f64_decimals(v: I256, decimals: u8) -> f64 {
    let is_negative = v.is_negative();
    let abs = if is_negative { -v } else { v };
    let bytes = abs.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    let raw = (hi as f64) * 2.0_f64.powi(128) + (lo as f64);
    let scaled = raw / 10_f64.powi(decimals as i32);
    if is_negative {
        -scaled
    } else {
        scaled
    }
}
