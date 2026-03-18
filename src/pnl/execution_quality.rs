//! Execution quality metrics (Section 10 of the roadmap).
//!
//! Computes metrics from existing pipeline data only. Metrics that require
//! additional data sources (reference price, pool depth, block context) return
//! `None` with a reason code — no fake precision.

use std::collections::HashMap;

use crate::engine::Transfer;
use crate::pnl::balance_simulation::simulate_peak_capital_at_risk;
use crate::pnl::types::TransactionPnL;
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

/// Compute execution quality metrics from pipeline data.
///
/// Metrics that require block-level context, reference prices, or pool state
/// are not computed and return `None` with a reason code.
pub fn compute_execution_quality(
    pnl: &TransactionPnL,
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    registry: Option<&dyn ProtocolRegistry>,
) -> ExecutionQuality {
    let mut eq = ExecutionQuality::default();
    let mut reasons = Vec::new();

    // Metric 1, 2: require reference price baseline (Phase 3 data source).
    reasons.push("price_improvement: requires_reference_price".to_string());
    reasons.push("realized_slippage: requires_pre_trade_quote".to_string());

    // Metric 4: requires pool depth data.
    reasons.push("liquidity_utilization: requires_pool_depth".to_string());

    // Metric 6: Venue concentration HHI (computable with registry).
    eq.venue_concentration_hhi = compute_venue_hhi(transfers, registry);
    if eq.venue_concentration_hhi.is_none() {
        reasons.push("venue_concentration: no_registry_or_no_protocol_matches".to_string());
    }

    // Metric 7: Gas-to-gross-alpha ratio.
    let gross_alpha = pnl.realized_pnl_usd.max(0.0);
    if gross_alpha > 1e-12 {
        eq.gas_to_gross_alpha_ratio = Some(pnl.gas_cost_usd / gross_alpha);
    } else {
        reasons.push("gas_to_alpha: no_positive_alpha".to_string());
    }

    // Metric 8: Net alpha retention.
    let total_costs = pnl.gas_cost_usd + pnl.flash_loan_fees_usd;
    let net_after_costs = pnl.realized_pnl_usd - total_costs;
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

/// Compute Herfindahl-Hirschman Index for venue (protocol) concentration.
///
/// Groups transfer volume by protocol using the registry, then computes
/// HHI = sum(share_i^2). Returns None if no registry or no transfers match.
fn compute_venue_hhi(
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
