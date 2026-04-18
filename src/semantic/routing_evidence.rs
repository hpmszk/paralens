//! Protocol-agnostic evidence for swap-like routing vs arbitrage-shaped flow.
//!
//! Signals are computed from **raw** primitives and flow (not collapsed topology), then
//! combined into `arb_likelihood` and a discrete hypothesis + confidence.

use std::collections::HashSet;

use alloy_primitives::{Address, I256, U256};

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind};

use super::narrative_types::RouteStep;

/// User-facing swap vs arb inference (evidence-backed).
#[derive(Clone, Debug, PartialEq)]
pub struct RoutingArbitrageEvidence {
    pub distinct_exchange_hubs: usize,
    pub multi_venue_raw: bool,
    pub route_cycle: bool,
    /// True when all assets on the cycle have known decimals (via `erc20_decimals` + native 18).
    pub cycle_product_reliable: bool,
    /// Human-normalized round-trip product minus 1, in basis points (positive ⇒ edge).
    pub cycle_edge_bps: Option<i64>,
    /// Two `Exchange` primitives share a net-zero `involved_address` (router-style link).
    pub net_zero_relay_links_exchanges: bool,
    /// From L7 PnL when present: realized PnL after gas > 0.
    pub initiator_realized_pnl_positive: Option<bool>,
    pub arb_score: f64,
    pub routing_score: f64,
    /// 0.0–1.0; `arb_score / (arb_score + routing_score)` when denominator positive.
    pub arb_likelihood: f64,
    pub hypothesis: String,
    pub hypothesis_confidence: String,
}

fn token_decimals<F>(asset: &AssetId, erc20_decimals: F) -> Option<u8>
where
    F: Fn(&Address) -> Option<u8>,
{
    match asset {
        AssetId::NativeEth => Some(18),
        AssetId::Erc20(a) => erc20_decimals(a),
        _ => None,
    }
}

fn u256_to_f64_lossy(x: U256) -> f64 {
    if x <= U256::from(u128::MAX) {
        return x.to::<u128>() as f64;
    }
    x.to_string().parse::<f64>().unwrap_or(f64::INFINITY)
}

fn is_net_zero_address(flow: &FlowState, addr: Address) -> bool {
    flow.per_address_asset
        .iter()
        .filter(|((a, _), _)| *a == addr)
        .all(|(_, e)| e.net == I256::ZERO)
}

fn exchange_hubs(primitives: &[Primitive]) -> HashSet<Address> {
    let mut hubs = HashSet::new();
    for p in primitives {
        if p.kind != PrimitiveKind::Exchange {
            continue;
        }
        for a in &p.involved_addresses {
            if *a != Address::ZERO {
                hubs.insert(*a);
            }
        }
    }
    hubs
}

fn relay_links_two_exchanges(flow: &FlowState, primitives: &[Primitive]) -> bool {
    let exchs: Vec<&Primitive> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .collect();
    for i in 0..exchs.len() {
        for j in (i + 1)..exchs.len() {
            for &addr in &exchs[i].involved_addresses {
                if addr == Address::ZERO {
                    continue;
                }
                if is_net_zero_address(flow, addr) && exchs[j].involved_addresses.contains(&addr) {
                    return true;
                }
            }
        }
    }
    false
}

fn route_has_cycle(route: &[RouteStep]) -> bool {
    if route.is_empty() {
        return false;
    }
    let inputs: HashSet<_> = route.iter().map(|s| s.input_asset).collect();
    let outputs: HashSet<_> = route.iter().map(|s| s.output_asset).collect();
    !inputs.is_disjoint(&outputs)
}

/// Pool hub for one directed leg `input -> output`: net negative in `input`, net positive in `output`.
fn hub_for_leg(
    flow: &FlowState,
    primitives: &[Primitive],
    input: AssetId,
    output: AssetId,
) -> Option<Address> {
    let mut cands: Vec<&Primitive> = primitives
        .iter()
        .filter(|p| {
            p.kind == PrimitiveKind::Exchange
                && p.involved_assets.contains(&input)
                && p.involved_assets.contains(&output)
        })
        .collect();
    cands.sort_by_key(|p| p.execution_order.unwrap_or(u32::MAX));

    for p in cands {
        for hub in &p.involved_addresses {
            let ni = flow
                .per_address_asset
                .get(&(*hub, input))
                .map(|e| e.net)
                .unwrap_or(I256::ZERO);
            let no = flow
                .per_address_asset
                .get(&(*hub, output))
                .map(|e| e.net)
                .unwrap_or(I256::ZERO);
            if ni < I256::ZERO && no > I256::ZERO {
                return Some(*hub);
            }
        }
    }
    None
}

/// Gross volume: pool sends `asset` out (when net seller) or receives in (when net buyer).
fn leg_gross_volumes(
    flow: &FlowState,
    hub: Address,
    input: AssetId,
    output: AssetId,
) -> Option<(U256, U256)> {
    let in_entry = flow.per_address_asset.get(&(hub, input))?;
    let out_entry = flow.per_address_asset.get(&(hub, output))?;
    if in_entry.net >= I256::ZERO || out_entry.net <= I256::ZERO {
        return None;
    }
    let in_vol = in_entry.gross_out;
    let out_vol = out_entry.gross_in;
    if in_vol.is_zero() || out_vol.is_zero() {
        return None;
    }
    Some((in_vol, out_vol))
}

/// Human-space product of leg ratios around the **ordered** route (only meaningful on a cycle).
fn cycle_human_product<F>(
    flow: &FlowState,
    primitives: &[Primitive],
    route: &[RouteStep],
    erc20_decimals: F,
) -> (bool, Option<f64>)
where
    F: Fn(&Address) -> Option<u8> + Copy,
{
    if !route_has_cycle(route) {
        return (false, None);
    }
    let mut prod_ln = 0.0_f64;
    for step in route {
        let Some(hub) = hub_for_leg(flow, primitives, step.input_asset, step.output_asset) else {
            return (false, None);
        };
        let Some((in_raw, out_raw)) =
            leg_gross_volumes(flow, hub, step.input_asset, step.output_asset)
        else {
            return (false, None);
        };
        let Some(d_in) = token_decimals(&step.input_asset, erc20_decimals) else {
            return (false, None);
        };
        let Some(d_out) = token_decimals(&step.output_asset, erc20_decimals) else {
            return (false, None);
        };
        let in_h = u256_to_f64_lossy(in_raw) / 10_f64.powi(d_in as i32);
        let out_h = u256_to_f64_lossy(out_raw) / 10_f64.powi(d_out as i32);
        if !in_h.is_finite() || !out_h.is_finite() || in_h <= 0.0 || out_h <= 0.0 {
            return (false, None);
        }
        let rate = out_h / in_h;
        prod_ln += rate.ln();
    }
    let p = prod_ln.exp();
    if !p.is_finite() {
        return (false, None);
    }
    (true, Some(p))
}

fn hypothesis_from_likelihood(l: f64) -> &'static str {
    if l >= 0.58 {
        "Arbitrage"
    } else if l <= 0.42 {
        "Swap"
    } else {
        "Ambiguous"
    }
}

fn confidence_label(
    arb_likelihood: f64,
    distinct_exchange_hubs: usize,
    cycle_reliable: bool,
    has_pnl: bool,
) -> &'static str {
    let margin = (arb_likelihood - 0.5).abs();
    let mut strong = 0u8;
    if cycle_reliable {
        strong += 1;
    }
    if has_pnl {
        strong += 1;
    }
    if distinct_exchange_hubs >= 2 {
        strong += 1;
    }
    if strong >= 2 && margin >= 0.18 {
        "High"
    } else if strong >= 1 && margin >= 0.12 {
        "Medium"
    } else {
        "Low"
    }
}

/// Build evidence from **raw** flow + primitives + narrative route + optional L7 outcome.
/// `initiator_realized_pnl_positive` is `Some(true/false)` when L7 ran and `atomic_profit_usd` sign is known;
/// `None` if no PnL or atomic profit is undefined.
/// `erc20_decimals` supplies decimals for ERC-20 legs (e.g. from registry / price layer); native ETH uses 18.
pub fn compute_routing_arbitrage_evidence<F>(
    flow: &FlowState,
    primitives: &[Primitive],
    route: &[RouteStep],
    _initiator: Address,
    initiator_realized_pnl_positive: Option<bool>,
    erc20_decimals: F,
) -> Option<RoutingArbitrageEvidence>
where
    F: Fn(&Address) -> Option<u8> + Copy,
{
    let exchange_count = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    if exchange_count == 0 {
        return None;
    }

    let hubs = exchange_hubs(primitives);
    let distinct_exchange_hubs = hubs.len();
    let multi_venue_raw = distinct_exchange_hubs >= 2;
    let route_cycle = route_has_cycle(route);
    let net_zero_relay_links_exchanges = relay_links_two_exchanges(flow, primitives);

    let (cycle_product_reliable, cycle_product) = if route_cycle && !route.is_empty() {
        cycle_human_product(flow, primitives, route, erc20_decimals)
    } else {
        (false, None)
    };

    let cycle_edge_bps = cycle_product.map(|p| {
        let edge = p - 1.0;
        (edge * 10_000.0).round() as i64
    });

    const EDGE_BPS_THRESHOLD: i64 = 25;
    let rate_favors_arb = cycle_product_reliable
        && cycle_edge_bps.map_or(false, |b| b > EDGE_BPS_THRESHOLD);
    let rate_favors_routing = cycle_product_reliable
        && cycle_edge_bps.map_or(false, |b| b < -EDGE_BPS_THRESHOLD);

    let mut arb_score = 0.0_f64;
    let mut routing_score = 0.0_f64;

    if multi_venue_raw {
        arb_score += 1.0;
    } else {
        routing_score += 0.75;
    }

    if rate_favors_arb {
        arb_score += 3.0;
    } else if rate_favors_routing {
        routing_score += 2.0;
    } else if cycle_product_reliable {
        routing_score += 1.25;
    } else {
        routing_score += 0.5;
    }

    match initiator_realized_pnl_positive {
        Some(true) => arb_score += 2.0,
        Some(false) => routing_score += 1.75,
        None => {
            routing_score += 0.25;
            arb_score += 0.25;
        }
    }

    if net_zero_relay_links_exchanges {
        routing_score += 2.0;
    }

    let denom = arb_score + routing_score;
    let arb_likelihood = if denom > 0.0 {
        (arb_score / denom).clamp(0.0, 1.0)
    } else {
        0.5
    };

    let hypothesis = hypothesis_from_likelihood(arb_likelihood).to_string();
    let hypothesis_confidence = confidence_label(
        arb_likelihood,
        distinct_exchange_hubs,
        cycle_product_reliable,
        initiator_realized_pnl_positive.is_some(),
    )
    .to_string();

    Some(RoutingArbitrageEvidence {
        distinct_exchange_hubs,
        multi_venue_raw,
        route_cycle,
        cycle_product_reliable,
        cycle_edge_bps,
        net_zero_relay_links_exchanges,
        initiator_realized_pnl_positive,
        arb_score,
        routing_score,
        arb_likelihood,
        hypothesis,
        hypothesis_confidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahash::AHashMap;
    use crate::engine::{Primitive, TransferRef};

    fn addr(b: u8) -> Address {
        let mut x = [0u8; 20];
        x[19] = b;
        Address::from(x)
    }

    #[test]
    fn no_exchange_returns_none() {
        let flow = FlowState {
            per_address_asset: AHashMap::new(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let out = compute_routing_arbitrage_evidence(&flow, &[], &[], addr(1), None, |_: &_| None);
        assert!(out.is_none());
    }

    #[test]
    fn two_distinct_hubs_is_multi_venue_raw() {
        let weth = AssetId::Erc20(crate::engine::MAINNET_WETH);
        let usdc = AssetId::Erc20(crate::engine::MAINNET_USDC);
        let p1 = addr(0x10);
        let p2 = addr(0x20);
        let flow = FlowState {
            per_address_asset: AHashMap::new(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let ex1 = Primitive::new(
            PrimitiveKind::Exchange,
            vec![p1],
            vec![weth, usdc],
            vec![TransferRef(0)],
        );
        let ex2 = Primitive::new(
            PrimitiveKind::Exchange,
            vec![p2],
            vec![weth, usdc],
            vec![TransferRef(1)],
        );
        let ev = compute_routing_arbitrage_evidence(
            &flow,
            &[ex1, ex2],
            &[],
            addr(1),
            None,
            |_: &_| None,
        )
        .unwrap();
        assert_eq!(ev.distinct_exchange_hubs, 2);
        assert!(ev.multi_venue_raw);
    }
}
