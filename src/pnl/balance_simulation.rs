//! Balance simulation for capital-at-risk analysis.
//!
//! Steps through transfers in execution order and tracks the initiator's
//! cumulative USD exposure to compute the peak capital at risk.

use std::collections::HashMap;

use crate::engine::{AssetId, Transfer};
use crate::pnl::price::stablecoin;
use crate::pnl::types::{TransactionPnL, ValuationMethod};

/// Result of a capital-at-risk simulation for a single transaction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapitalAtRisk {
    pub peak_capital_at_risk_usd: Option<f64>,
    pub reason_code: Option<String>,
}

/// Simulate peak capital at risk by stepping through transfers in execution order.
///
/// For each transfer involving the initiator, we accumulate the USD change to
/// the initiator's position. The peak negative balance (largest cumulative
/// outflow before inflows compensate) is the capital at risk.
///
/// Uses PnL prices when available; falls back to stablecoin peg (1.0) for known
/// stablecoins when pricing failed.
pub fn simulate_peak_capital_at_risk(
    pnl: &TransactionPnL,
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
) -> CapitalAtRisk {
    let mut price_map: HashMap<AssetId, (f64, u8)> = pnl
        .per_asset_net
        .iter()
        .filter(|a| a.valuation_method != ValuationMethod::Unpriced && a.price_used > 0.0)
        .map(|a| (a.asset, (a.price_used, a.decimals)))
        .collect();

    let initiator_transfers: Vec<&Transfer> = transfers
        .iter()
        .filter(|t| t.from == initiator || t.to == initiator)
        .collect();

    if initiator_transfers.is_empty() {
        // If we have no initiator-touching transfers and no price context either, prefer the
        // "no priced assets" signal (this typically means valuation never ran / produced per-asset
        // entries). Otherwise, we truly have a transfer-flow gap for the initiator.
        let reason = if price_map.is_empty() {
            "no_priced_assets"
        } else {
            "no_initiator_transfer_flow"
        };
        return CapitalAtRisk {
            peak_capital_at_risk_usd: None,
            reason_code: Some(reason.to_string()),
        };
    }

    if price_map.is_empty() {
        for t in &initiator_transfers {
            if let AssetId::Erc20(addr) = t.asset {
                if stablecoin::is_stablecoin(addr) {
                    let decimals = crate::pnl::price::constants::KNOWN_DECIMALS
                        .get(&addr)
                        .copied()
                        .unwrap_or(18);
                    price_map.insert(t.asset, (1.0, decimals));
                }
            }
        }
    }

    if price_map.is_empty() {
        return CapitalAtRisk {
            peak_capital_at_risk_usd: None,
            reason_code: Some("no_priced_assets".to_string()),
        };
    }

    let mut sorted: Vec<&Transfer> = initiator_transfers;
    sorted.sort_by_key(|t| t.execution_index);

    let mut cumulative_usd = 0.0_f64;
    let mut peak_negative = 0.0_f64;
    let mut any_nonzero = false;

    for t in &sorted {
        let is_outflow = t.from == initiator;
        let is_inflow = t.to == initiator;

        let usd_change = match price_map.get(&t.asset) {
            Some(&(price, decimals)) => {
                let raw = amount_to_f64(&t.amount, decimals);
                if raw.abs() > 1e-18 {
                    any_nonzero = true;
                }
                raw * price
            }
            None => continue,
        };

        if is_outflow {
            cumulative_usd -= usd_change;
        }
        if is_inflow {
            cumulative_usd += usd_change;
        }

        if cumulative_usd < peak_negative {
            peak_negative = cumulative_usd;
        }
    }

    if !any_nonzero {
        return CapitalAtRisk {
            peak_capital_at_risk_usd: Some(0.0),
            reason_code: Some("all_priced_assets_zero_amount".to_string()),
        };
    }

    let peak = (-peak_negative).max(0.0);
    if peak < 1e-12 {
        return CapitalAtRisk {
            peak_capital_at_risk_usd: Some(0.0),
            reason_code: None,
        };
    }

    CapitalAtRisk {
        peak_capital_at_risk_usd: Some(peak),
        reason_code: None,
    }
}

fn amount_to_f64(amount: &alloy_primitives::U256, decimals: u8) -> f64 {
    let bytes = amount.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    let raw = (hi as f64) * 2.0_f64.powi(128) + (lo as f64);
    raw / 10_f64.powi(decimals as i32)
}
