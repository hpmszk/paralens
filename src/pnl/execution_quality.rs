//! Execution quality metrics (Section 10 of the roadmap).
//!
//! Computes metrics from pipeline data. When a `PriceProvider` is available,
//! fetches reference prices (block-1) for price improvement and slippage.
//! Metrics that require additional data return `None` with a reason code.

use std::collections::HashMap;

use crate::engine::{AssetId, Transfer};
use crate::pnl::balance_simulation::simulate_peak_capital_at_risk;
use crate::pnl::execution_pricing::{derive_execution_context, ExecutionPricingContext};
use crate::pnl::price::{PoolDepthProvider, PriceProvider};
use crate::pnl::types::{TransactionPnL, ValuationMethod};
use crate::registry::ProtocolRegistry;

/// Execution quality metrics as outlined in the roadmap table.
///
/// All fields are optional to allow explicit `None` plus reason codes
/// when data is unavailable or a metric is not computed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExecutionQuality {
    /// Metric 1 -- Price improvement vs reference (bps).
    pub price_improvement_bps: Option<f64>,
    /// Metric 2 -- Realized slippage vs pre-trade quote (bps).
    pub realized_slippage_bps: Option<f64>,
    /// Metric 4 -- Liquidity utilization ratio.
    pub liquidity_utilization_ratio: Option<f64>,
    /// Metric 6 -- Venue concentration HHI (0..1).
    pub venue_concentration_hhi: Option<f64>,
    /// Metric 7 -- Gas-to-gross-alpha ratio.
    pub gas_to_gross_alpha_ratio: Option<f64>,
    /// Metric 8 -- Net alpha retention (%).
    pub net_alpha_retention_pct: Option<f64>,
    /// Metric 9 -- Capital efficiency (return on peak capital at risk).
    pub capital_efficiency: Option<f64>,
    /// Peak capital at risk in USD (from balance simulation).
    pub peak_capital_at_risk_usd: Option<f64>,
    /// Metric 10 -- Gas competitiveness percentile within block.
    pub gas_competitiveness_percentile: Option<f64>,
    /// Machine-readable reason codes for missing metrics.
    pub reason_codes: Vec<String>,
}

/// Compute execution quality metrics from pipeline data (sync, no reference prices).
///
/// Use `compute_execution_quality_async` when a `PriceProvider` is available for
/// full metrics including price improvement and realized slippage.
pub fn compute_execution_quality(
    pnl: &TransactionPnL,
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    registry: Option<&dyn ProtocolRegistry>,
) -> ExecutionQuality {
    compute_execution_quality_inner(pnl, transfers, initiator, registry, None, None)
}

/// Compute execution quality with reference prices and pool depth (async).
///
/// When `price_provider` is provided and block_number > 1, fetches reference prices
/// at block-1 for price improvement and realized slippage.
pub async fn compute_execution_quality_async(
    pnl: &TransactionPnL,
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    registry: Option<&dyn ProtocolRegistry>,
    price_provider: Option<&dyn PriceProvider>,
    pool_depth_provider: Option<&dyn PoolDepthProvider>,
    block_number: u64,
    primitives: &[crate::engine::Primitive],
    semantic: &crate::semantic::SemanticClassification,
) -> ExecutionQuality {
    let price_map = build_price_map(pnl);
    let ctx = derive_execution_context(transfers, primitives, semantic, &price_map);

    let (price_improvement, realized_slippage, liquidity_util) =
        if let Some(provider) = price_provider {
            if block_number > 1 {
                let ref_block = block_number - 1;
                match compute_price_metrics(
                    provider,
                    pool_depth_provider,
                    &ctx,
                    pnl,
                    ref_block,
                    block_number,
                )
                .await
                {
                    Some((pi, rs, lu)) => (Some(pi), Some(rs), lu),
                    None => (None, None, None),
                }
            } else {
                (None, None, None)
            }
        } else {
            (None, None, None)
        };

    compute_execution_quality_inner(
        pnl,
        transfers,
        initiator,
        registry,
        price_improvement,
        Some((realized_slippage, liquidity_util)),
    )
}

/// Inner implementation: shared logic for sync and async paths.
fn compute_execution_quality_inner(
    pnl: &TransactionPnL,
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    registry: Option<&dyn ProtocolRegistry>,
    price_improvement_bps: Option<f64>,
    slippage_and_liquidity: Option<(Option<f64>, Option<f64>)>,
) -> ExecutionQuality {
    let mut eq = ExecutionQuality::default();
    let mut reasons = Vec::new();

    // Metric 1: Price improvement.
    if let Some(pi) = price_improvement_bps {
        eq.price_improvement_bps = Some(pi);
    } else {
        reasons.push("price_improvement: requires_reference_price".to_string());
    }

    // Metric 2: Realized slippage.
    let (realized_slippage, liquidity_util) = slippage_and_liquidity.unwrap_or((None, None));
    if let Some(rs) = realized_slippage {
        eq.realized_slippage_bps = Some(rs);
    } else {
        reasons.push("realized_slippage: requires_pre_trade_quote".to_string());
    }

    // Metric 4: Liquidity utilization.
    if let Some(lu) = liquidity_util {
        eq.liquidity_utilization_ratio = Some(lu);
    } else {
        reasons.push("liquidity_utilization: requires_pool_depth".to_string());
    }

    // Metric 6: Venue concentration HHI (USD-weighted when prices available).
    eq.venue_concentration_hhi = compute_venue_hhi_usd(transfers, registry, pnl);
    if eq.venue_concentration_hhi.is_none() {
        reasons.push("venue_concentration: no_registry_or_no_protocol_matches".to_string());
    }

    // Metric 7: Gas-to-gross-alpha ratio (atomic surplus only — not swap residual).
    let gross_alpha = pnl.atomic_profit_usd.unwrap_or(0.0).max(0.0);
    if gross_alpha > 1e-12 {
        eq.gas_to_gross_alpha_ratio = Some(pnl.gas_cost_usd / gross_alpha);
    } else {
        reasons.push("gas_to_alpha: no_positive_alpha".to_string());
    }

    // Metric 8: Net alpha retention. `strategy_net_after_costs_usd` is already net of gas + flash.
    let net_after_costs = pnl.strategy_net_after_costs_usd;
    if gross_alpha > 1e-12 {
        eq.net_alpha_retention_pct = Some((net_after_costs / gross_alpha) * 100.0);
    } else {
        reasons.push("net_alpha_retention: no_positive_alpha".to_string());
    }

    // Metric 9: Capital efficiency (via balance simulation).
    let car = simulate_peak_capital_at_risk(pnl, transfers, initiator);
    eq.peak_capital_at_risk_usd = car.peak_capital_at_risk_usd;
    match car.peak_capital_at_risk_usd {
        Some(peak) if peak > 1e-12 => {
            eq.capital_efficiency = Some(net_after_costs / peak);
        }
        _ => {
            if let Some(reason) = car.reason_code {
                reasons.push(format!("capital_efficiency: {reason}"));
            } else {
                reasons.push("capital_efficiency: zero_peak_capital".to_string());
            }
        }
    }

    // Metric 10: requires block-level gas distribution.
    reasons.push("gas_competitiveness: requires_block_context".to_string());

    eq.reason_codes = reasons;
    eq
}

fn asset_pair_addresses(
    a: AssetId,
    b: AssetId,
) -> (alloy_primitives::Address, alloy_primitives::Address) {
    use crate::pnl::price::constants;
    let to_addr = |id: AssetId| match id {
        AssetId::NativeEth => constants::WETH,
        AssetId::Erc20(addr) => addr,
        AssetId::Nft(addr, _) | AssetId::Erc1155(addr, _) => addr,
    };
    (to_addr(a), to_addr(b))
}

fn build_price_map(pnl: &TransactionPnL) -> HashMap<AssetId, (f64, u8)> {
    pnl.per_asset_net
        .iter()
        .filter(|a| a.valuation_method != ValuationMethod::Unpriced && a.price_used > 0.0)
        .map(|a| (a.asset, (a.price_used, a.decimals)))
        .collect()
}

/// Compute price improvement, realized slippage, and liquidity utilization from execution context.
async fn compute_price_metrics(
    provider: &dyn PriceProvider,
    pool_depth_provider: Option<&dyn PoolDepthProvider>,
    ctx: &ExecutionPricingContext,
    pnl: &TransactionPnL,
    ref_block: u64,
    _exec_block: u64,
) -> Option<(f64, f64, Option<f64>)> {
    if ctx.route_hops.is_empty() {
        return None;
    }

    let price_map = build_price_map(pnl);
    let mut weighted_improvement = 0.0_f64;
    let mut weighted_slippage = 0.0_f64;
    let mut total_weight = 0.0_f64;
    let mut total_notional = 0.0_f64;
    let mut weighted_util = 0.0_f64;

    for hop in &ctx.route_hops {
        if hop.notional_usd < 1e-6 {
            continue;
        }

        let (price_in, dec_in) = price_map.get(&hop.token_in).copied().unwrap_or((0.0, 18));
        let (_price_out, dec_out) = price_map.get(&hop.token_out).copied().unwrap_or((0.0, 18));

        let amt_in = hop.amount_in as f64 / 10_f64.powi(dec_in as i32);
        let amt_out = hop.amount_out as f64 / 10_f64.powi(dec_out as i32);
        if amt_out < 1e-18 {
            continue;
        }

        let execution_price_out = amt_in * price_in / amt_out;

        let ref_quote_out = provider
            .price_at_block(&hop.token_out, ref_block)
            .await
            .ok();
        let ref_price_out = ref_quote_out.as_ref().map(|q| q.price_usd).unwrap_or(0.0);

        if ref_price_out <= 0.0 {
            continue;
        }

        let improvement_bps = (ref_price_out - execution_price_out) / ref_price_out * 10_000.0;
        let slippage_bps = (execution_price_out - ref_price_out) / ref_price_out * 10_000.0;

        weighted_improvement += improvement_bps * hop.notional_usd;
        weighted_slippage += slippage_bps * hop.notional_usd;
        total_weight += hop.notional_usd;
        total_notional += hop.notional_usd;

        if let Some(pdp) = pool_depth_provider {
            let (addr_a, addr_b) = asset_pair_addresses(hop.token_in, hop.token_out);
            if let Some(depth) = pdp.pool_depth_usd(addr_a, addr_b, ref_block).await {
                if depth > 1e-6 && hop.notional_usd > 1e-12 {
                    let util = (hop.notional_usd / depth).min(1.0);
                    weighted_util += util * hop.notional_usd;
                }
            }
        }
    }

    if total_weight < 1e-12 {
        return None;
    }

    let avg_improvement = weighted_improvement / total_weight;
    let avg_slippage = weighted_slippage / total_weight;

    let liquidity_util = if total_notional > 1e-12 && weighted_util > 0.0 {
        Some(weighted_util / total_notional)
    } else {
        None
    };

    Some((avg_improvement, avg_slippage, liquidity_util))
}

/// Compute Herfindahl-Hirschman Index for venue concentration (USD-weighted).
fn compute_venue_hhi_usd(
    transfers: &[Transfer],
    registry: Option<&dyn ProtocolRegistry>,
    pnl: &TransactionPnL,
) -> Option<f64> {
    let reg = registry?;
    if transfers.is_empty() {
        return None;
    }

    let price_map = build_price_map(pnl);
    let mut volume_by_venue: HashMap<String, f64> = HashMap::new();
    let mut total_volume_usd = 0.0_f64;

    for t in transfers {
        let venue_id = reg
            .lookup_protocol(&t.from)
            .or_else(|| reg.lookup_protocol(&t.to))
            .map(|p| p.id.0)
            .unwrap_or_else(|| "unknown".to_string());

        let (price, dec) = price_map.get(&t.asset).copied().unwrap_or((0.0, 18));
        let amount_usd = if price > 0.0 {
            let amt = t.amount.to::<u128>() as f64;
            amt / 10_f64.powi(dec as i32) * price
        } else {
            t.amount.to::<u128>() as f64
        };

        *volume_by_venue.entry(venue_id).or_insert(0.0) += amount_usd;
        total_volume_usd += amount_usd;
    }

    if total_volume_usd < 1e-12 {
        return compute_venue_hhi_raw(transfers, registry);
    }

    let hhi: f64 = volume_by_venue
        .values()
        .map(|v| {
            let share = *v / total_volume_usd;
            share * share
        })
        .sum();

    Some(hhi)
}

/// Fallback: raw amount-based HHI when no USD prices.
fn compute_venue_hhi_raw(
    transfers: &[Transfer],
    registry: Option<&dyn ProtocolRegistry>,
) -> Option<f64> {
    let reg = registry?;
    if transfers.is_empty() {
        return None;
    }

    let mut volume_by_venue: HashMap<String, u128> = HashMap::new();
    let mut total_volume: u128 = 0;

    for t in transfers {
        let venue_id = reg
            .lookup_protocol(&t.from)
            .or_else(|| reg.lookup_protocol(&t.to))
            .map(|p| p.id.0)
            .unwrap_or_else(|| "unknown".to_string());

        let amount_proxy = t.amount.to::<u128>();
        *volume_by_venue.entry(venue_id).or_insert(0) += amount_proxy;
        total_volume += amount_proxy;
    }

    if total_volume == 0 {
        return None;
    }

    let hhi: f64 = volume_by_venue
        .values()
        .map(|v| {
            let share = *v as f64 / total_volume as f64;
            share * share
        })
        .sum();

    Some(hhi)
}
