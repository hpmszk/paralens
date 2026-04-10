//! Execution pricing context: derives traded asset pairs, route hops, and per-hop notionals
//! from transfers, primitives, and semantic classification for elite execution quality metrics.

use std::collections::HashMap;

use crate::engine::{AssetId, Primitive, PrimitiveKind, Transfer};
use crate::semantic::SemanticClassification;

/// One hop in the execution route: token_in -> token_out with notional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteHop {
    pub token_in: AssetId,
    pub token_out: AssetId,
    /// Approximate notional in USD (from PnL per-asset prices when available).
    pub notional_usd: f64,
    /// Raw amount in (for utilization calculations).
    pub amount_in: u128,
    /// Raw amount out.
    pub amount_out: u128,
}

/// Execution pricing context: traded pairs, route hops, and aggregate notional.
#[derive(Clone, Debug, Default)]
pub struct ExecutionPricingContext {
    pub route_hops: Vec<RouteHop>,
    pub total_trade_notional_usd: f64,
    /// Assets involved in exchange-like flows (for reference price lookup).
    pub traded_assets: Vec<AssetId>,
}

/// Derive execution pricing context from transfers, primitives, semantic, and PnL prices.
///
/// Uses economic_narrative.route for the canonical route; falls back to inferring from
/// Exchange primitives + initiator-touching transfers when route is empty.
pub fn derive_execution_context(
    transfers: &[Transfer],
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    price_map: &HashMap<AssetId, (f64, u8)>,
) -> ExecutionPricingContext {
    let route = &semantic.economic_narrative.route;
    let initiator = if semantic.user_boundary_address.is_zero() {
        semantic.effective_initiator
    } else {
        semantic.user_boundary_address
    };

    if route.is_empty() {
        return infer_from_exchange_primitives(transfers, primitives, initiator, price_map);
    }

    let mut route_hops = Vec::new();
    let mut total_notional = 0.0_f64;
    let mut traded_assets = Vec::new();

    for step in route {
        let (amount_in, amount_out) =
            infer_hop_amounts(transfers, initiator, step.input_asset, step.output_asset);
        if amount_in == 0 && amount_out == 0 {
            continue;
        }

        let (price_in, dec_in) = price_map
            .get(&step.input_asset)
            .copied()
            .unwrap_or((0.0, 18));
        let (price_out, _dec_out) = price_map
            .get(&step.output_asset)
            .copied()
            .unwrap_or((0.0, 18));

        let amt_in_f64 = amount_in as f64 / 10_f64.powi(dec_in as i32);
        let notional_usd = if price_in > 0.0 {
            amt_in_f64 * price_in
        } else if price_out > 0.0 {
            (amount_out as f64 / 10_f64.powi(18)) * price_out
        } else {
            0.0
        };

        route_hops.push(RouteHop {
            token_in: step.input_asset,
            token_out: step.output_asset,
            notional_usd,
            amount_in,
            amount_out,
        });
        total_notional += notional_usd;
        if !traded_assets.contains(&step.input_asset) {
            traded_assets.push(step.input_asset);
        }
        if !traded_assets.contains(&step.output_asset) {
            traded_assets.push(step.output_asset);
        }
    }

    ExecutionPricingContext {
        route_hops,
        total_trade_notional_usd: total_notional,
        traded_assets,
    }
}

/// Infer route from Exchange primitives when economic_narrative.route is empty.
fn infer_from_exchange_primitives(
    transfers: &[Transfer],
    primitives: &[Primitive],
    initiator: alloy_primitives::Address,
    price_map: &HashMap<AssetId, (f64, u8)>,
) -> ExecutionPricingContext {
    let exchange_prims: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .collect();

    if exchange_prims.is_empty() {
        return ExecutionPricingContext::default();
    }

    let mut route_hops = Vec::new();
    let mut total_notional = 0.0_f64;
    let mut traded_assets = Vec::new();

    for prim in exchange_prims {
        let assets: Vec<AssetId> = prim.involved_assets.iter().cloned().collect();
        if assets.len() < 2 {
            continue;
        }

        for window in assets.windows(2) {
            let (token_in, token_out) = (window[0], window[1]);
            let (amount_in, amount_out) =
                infer_hop_amounts(transfers, initiator, token_in, token_out);
            if amount_in == 0 && amount_out == 0 {
                continue;
            }

            let (price_in, dec_in) = price_map.get(&token_in).copied().unwrap_or((0.0, 18));
            let amt_in_f64 = amount_in as f64 / 10_f64.powi(dec_in as i32);
            let notional_usd = amt_in_f64 * price_in;

            route_hops.push(RouteHop {
                token_in,
                token_out,
                notional_usd,
                amount_in,
                amount_out,
            });
            total_notional += notional_usd;
            if !traded_assets.contains(&token_in) {
                traded_assets.push(token_in);
            }
            if !traded_assets.contains(&token_out) {
                traded_assets.push(token_out);
            }
        }
    }

    ExecutionPricingContext {
        route_hops,
        total_trade_notional_usd: total_notional,
        traded_assets,
    }
}

/// Infer amount_in and amount_out for a hop from initiator-touching transfers.
/// amount_in = initiator outflow of token_in; amount_out = initiator inflow of token_out.
fn infer_hop_amounts(
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    token_in: AssetId,
    token_out: AssetId,
) -> (u128, u128) {
    let mut amount_in = 0u128;
    let mut amount_out = 0u128;

    for t in transfers {
        if t.asset == token_in && t.from == initiator {
            amount_in += t.amount.to::<u128>();
        }
        if t.asset == token_out && t.to == initiator {
            amount_out += t.amount.to::<u128>();
        }
    }

    (amount_in, amount_out)
}
