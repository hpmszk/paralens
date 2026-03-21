//! Layer 6A — Economic causal narrative builder (registry-free).
//!
//! Builds EconomicNarrative from flow, economic context, and primitives.
//! Each dimension (funding, route, profit, capital, supply, core strategy) is computed independently.

use alloy_primitives::{Address, I256, U256};
use std::collections::HashMap;

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind, Transfer};
use crate::stratergy_topology::collapsed_exchange_count;

use super::economic::EconomicContext;
use super::narrative_types::{
    CapitalModel, CoreStrategy, EconomicNarrative, FundingStrategy, NarrativeSupplyEffect,
    ProfitSummary, RouteStep, StrategyDimensions,
};
use super::types::CounterpartyRole;

/// Build full economic narrative from flow, context, primitives, and optionally transfers (for exact flash loan amounts).
pub fn build_economic_narrative(
    flow: &FlowState,
    ctx: &EconomicContext<'_>,
    primitives: &[Primitive],
    transfers: Option<&[Transfer]>,
) -> EconomicNarrative {
    let funding_strategy = infer_funding_strategy(flow, ctx, transfers);
    let route = build_route(flow, primitives);
    let core_strategy = infer_core_strategy(&route, ctx, primitives);
    // Only report profit for Arbitrage (cycle + gain). For Swap/MultiHopTrade, positive nets are swap outputs, not profit.
    let profit = if core_strategy == CoreStrategy::Arbitrage {
        extract_profit(ctx)
    } else {
        vec![]
    };
    let capital_model = infer_capital_model(&funding_strategy, ctx);
    let supply_effect = infer_supply_effect(primitives);

    let strategy = StrategyDimensions {
        core_strategy,
        funding_strategy,
        capital_model,
        supply_effect,
    };

    EconomicNarrative {
        strategy,
        route,
        profit,
    }
}

/// Profit = initiator net delta per asset where net > 0.
fn extract_profit(ctx: &EconomicContext<'_>) -> Vec<ProfitSummary> {
    // For MEV-style arbitrage cycles, the EOA "initiator" often has ~0 profit
    // (it only funds the bot contract). In that case, profit should be
    // attributed to the address that actually holds the net-positive leg.
    //
    // We keep the original behavior when the initiator has positives.
    let initiator_nets = match ctx.token_deltas.get(&ctx.initiator) {
        Some(m) => m,
        None => return vec![],
    };

    let initiator_has_profit = initiator_nets.values().any(|n| *n > I256::ZERO);

    let profit_actor: &HashMap<AssetId, I256> = if initiator_has_profit {
        initiator_nets
    } else {
        // Align with `economic_summary.counterparty_roles`:
        // "Recipient" = address with any positive nets and no negative nets.
        let token_contract_addrs: std::collections::HashSet<Address> = ctx
            .mints
            .iter()
            .map(|m| m.recipient)
            .chain(ctx.burns.iter().map(|b| b.from))
            .collect();

        let mut recipient_addrs: Vec<Address> = ctx
            .token_deltas
            .iter()
            .filter(|(addr, _)| **addr != ctx.initiator && **addr != Address::ZERO)
            .filter_map(|(addr, nets)| {
                let any_positive = nets.values().any(|n| *n > I256::ZERO);
                let any_negative = nets.values().any(|n| *n < I256::ZERO);

                let role = if token_contract_addrs.contains(addr) {
                    CounterpartyRole::TokenContract
                } else if !any_positive && !any_negative {
                    CounterpartyRole::Relay
                } else if any_positive && !any_negative {
                    CounterpartyRole::Recipient
                } else if any_negative && !any_positive {
                    CounterpartyRole::Source
                } else {
                    CounterpartyRole::Transformer
                };

                role.eq(&CounterpartyRole::Recipient).then_some(*addr)
            })
            .collect();

        recipient_addrs.sort_by_key(|a| a.0);

        if let Some(addr) = recipient_addrs.first() {
            ctx.token_deltas.get(addr).unwrap_or(initiator_nets)
        } else {
            // Fallback: pick actor with max sum of positive token deltas.
            let mut best_nets: Option<&HashMap<AssetId, I256>> = None;
            let mut best_score: I256 = I256::ZERO;

            for (_, nets) in &ctx.token_deltas {
                let score: I256 = nets.values().filter(|n| **n > I256::ZERO).cloned().sum();
                if score > best_score {
                    best_score = score;
                    best_nets = Some(nets);
                }
            }

            best_nets.unwrap_or(initiator_nets)
        }
    };

    let mut profit: Vec<ProfitSummary> = profit_actor
        .iter()
        .filter(|(_, net)| **net > I256::ZERO)
        .map(|(asset, amount)| ProfitSummary {
            asset: *asset,
            amount: *amount,
        })
        .collect();
    profit.sort_by_cached_key(|p| asset_sort_key(&p.asset));
    profit
}

fn asset_sort_key(a: &AssetId) -> (u8, Vec<u8>) {
    match a {
        AssetId::NativeEth => (0, vec![]),
        AssetId::Erc20(addr) => (1, addr.0.to_vec()),
        AssetId::Nft(addr, id) => {
            let mut v = addr.0.to_vec();
            v.extend_from_slice(&id.to_be_bytes::<32>());
            (2, v)
        }
        AssetId::Erc1155(addr, id) => {
            let mut v = addr.0.to_vec();
            v.extend_from_slice(&id.to_be_bytes::<32>());
            (3, v)
        }
    }
}

/// Flash loan: initiator has I(a) > 0 and O(a) > 0 for some asset a (round-trip); borrow origin ≠ initiator (Mint or round-trip primitive).
/// Net in that asset may be positive (profitable flash arbitrage: borrow X, repay X+ε, profit elsewhere or in same asset).
/// When `transfers` is provided, borrowed/repaid are computed from lender↔initiator transfer pairs (pairwise); otherwise from flow gross in/out.
fn infer_funding_strategy(
    flow: &FlowState,
    ctx: &EconomicContext<'_>,
    transfers: Option<&[Transfer]>,
) -> FundingStrategy {
    let initiator = ctx.initiator;
    let mut round_trip_assets: Vec<(AssetId, U256, U256)> = Vec::new();

    for ((addr, asset), entry) in &flow.per_address_asset {
        if *addr != initiator {
            continue;
        }
        if entry.gross_in == U256::ZERO || entry.gross_out == U256::ZERO {
            continue;
        }
        let borrowed = entry.gross_in;
        let repaid = entry.gross_out;
        round_trip_assets.push((*asset, borrowed, repaid));
    }

    let has_mint_to_initiator = |asset: AssetId| {
        ctx.mints
            .iter()
            .any(|m| m.recipient == initiator && m.asset == asset)
    };
    let has_round_trip_primitive_for_asset = |asset: AssetId| {
        ctx.primitives.iter().any(|p| {
            p.kind == PrimitiveKind::RoundTripSameAsset
                && p.involved_addresses.contains(&initiator)
                && p.involved_assets.contains(&asset)
        })
    };

    if round_trip_assets.is_empty() {
        let any_inflow = flow
            .per_address_asset
            .iter()
            .any(|((a, _), e)| *a == initiator && e.gross_in > U256::ZERO);
        return if any_inflow {
            FundingStrategy::PreFunded
        } else {
            FundingStrategy::None
        };
    }

    // Borrow origin must be explicit: mint / RoundTripSameAsset primitive, or the same
    // counterparty lending and being repaid via transfers. A pool with negative net in the
    // borrowed asset is normal swap flow, not a flash lender.
    let has_explicit_flash_evidence =
        |asset: AssetId| {
            has_mint_to_initiator(asset)
                || has_round_trip_primitive_for_asset(asset)
                || transfers.is_some_and(|t| pairwise_flash_amounts(t, initiator, asset).is_some())
        };
    let with_borrow_origin: Vec<_> = round_trip_assets
        .into_iter()
        .filter(|(asset, _, _)| has_explicit_flash_evidence(*asset))
        .collect();

    if with_borrow_origin.is_empty() {
        return FundingStrategy::PreFunded;
    }

    let dominant = if with_borrow_origin.len() == 1 {
        with_borrow_origin.into_iter().next()
    } else {
        with_borrow_origin.into_iter().max_by_key(|(_, b, _)| *b)
    };
    match dominant {
        Some((asset, gross_in, gross_out)) => {
            let (borrowed, repaid) = transfers
                .and_then(|t| pairwise_flash_amounts(t, initiator, asset))
                .unwrap_or((gross_in, gross_out));
            let fee = repaid.saturating_sub(borrowed);
            FundingStrategy::FlashLoan {
                asset,
                borrowed,
                repaid,
                fee,
            }
        }
        None => FundingStrategy::Mixed,
    }
}

/// From transfers: for asset A, find lender L with L→initiator and initiator→L; return (borrowed, repaid) for the dominant such pair (max borrowed with repaid >= borrowed).
fn pairwise_flash_amounts(
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    asset: AssetId,
) -> Option<(U256, U256)> {
    use std::collections::HashMap;
    type Addr = alloy_primitives::Address;
    let mut in_from: HashMap<Addr, U256> = HashMap::new();
    let mut out_to: HashMap<Addr, U256> = HashMap::new();
    for t in transfers {
        if t.asset != asset {
            continue;
        }
        if t.to == initiator {
            *in_from.entry(t.from).or_insert(U256::ZERO) += t.amount;
        }
        if t.from == initiator {
            *out_to.entry(t.to).or_insert(U256::ZERO) += t.amount;
        }
    }
    let mut best: Option<(U256, U256)> = None;
    for (lender, &borrowed) in &in_from {
        if let Some(&repaid) = out_to.get(lender) {
            if repaid >= borrowed {
                if best.map(|(b, _)| borrowed > b).unwrap_or(true) {
                    best = Some((borrowed, repaid));
                }
            }
        }
    }
    best
}

/// Route: Exchange primitives → (input_asset, output_asset) per step, ordered by execution_order then capital continuity.
fn build_route(flow: &FlowState, primitives: &[Primitive]) -> Vec<RouteStep> {
    let mut exchanges: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .collect();
    exchanges.sort_by_cached_key(|p| p.execution_order.unwrap_or(u32::MAX));

    let mut steps: Vec<RouteStep> = Vec::new();
    for p in exchanges {
        let (inputs, outputs): (Vec<AssetId>, Vec<AssetId>) = p
            .involved_addresses
            .iter()
            .find_map(|addr| {
                let mut ins = Vec::new();
                let mut outs = Vec::new();
                for asset in &p.involved_assets {
                    if let Some(entry) = flow.per_address_asset.get(&(*addr, *asset)) {
                        if entry.net < I256::ZERO {
                            ins.push(*asset);
                        } else if entry.net > I256::ZERO {
                            outs.push(*asset);
                        }
                    }
                }
                if ins.is_empty() || outs.is_empty() {
                    None
                } else {
                    Some((ins, outs))
                }
            })
            .unwrap_or_default();
        if let (Some(&in_asset), Some(&out_asset)) = (inputs.first(), outputs.first()) {
            steps.push(RouteStep {
                input_asset: in_asset,
                output_asset: out_asset,
            });
        }
    }
    order_route_by_capital_continuity(&mut steps);
    steps
}

fn order_route_by_capital_continuity(route: &mut Vec<RouteStep>) {
    if route.len() <= 1 {
        return;
    }
    let mut ordered = Vec::with_capacity(route.len());
    let mut used = vec![false; route.len()];
    let mut current_output: Option<AssetId> = None;
    for _ in 0..route.len() {
        let mut found = false;
        for (i, step) in route.iter().enumerate() {
            if used[i] {
                continue;
            }
            let matches = match current_output {
                None => true,
                Some(out) => step.input_asset == out,
            };
            if matches {
                ordered.push(step.clone());
                used[i] = true;
                current_output = Some(step.output_asset);
                found = true;
                break;
            }
        }
        if !found {
            let first_unused = route.iter().enumerate().find(|(i, _)| !used[*i]);
            if let Some((i, step)) = first_unused {
                ordered.push(step.clone());
                used[i] = true;
                current_output = Some(step.output_asset);
            } else {
                break;
            }
        }
    }
    *route = ordered;
}

fn infer_capital_model(funding: &FundingStrategy, ctx: &EconomicContext<'_>) -> CapitalModel {
    let borrowed_capital = matches!(
        funding,
        FundingStrategy::FlashLoan { .. } | FundingStrategy::Mixed
    );
    let initiator_nets = ctx.token_deltas.get(&ctx.initiator);
    let has_negative = initiator_nets
        .map(|m| m.values().any(|n| *n < I256::ZERO))
        .unwrap_or(false);
    let external_capital_required = has_negative && !borrowed_capital;
    let atomic_closure = !has_negative || borrowed_capital;
    CapitalModel {
        borrowed_capital,
        external_capital_required,
        atomic_closure,
    }
}

fn infer_supply_effect(primitives: &[Primitive]) -> NarrativeSupplyEffect {
    let has_mint = primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);
    let has_burn = primitives.iter().any(|p| p.kind == PrimitiveKind::Burn);
    match (has_mint, has_burn) {
        (true, true) => NarrativeSupplyEffect::MintAndBurn,
        (true, false) => NarrativeSupplyEffect::Mint,
        (false, true) => NarrativeSupplyEffect::Burn,
        (false, false) => NarrativeSupplyEffect::None,
    }
}

fn infer_core_strategy(
    route: &[RouteStep],
    ctx: &EconomicContext<'_>,
    primitives: &[Primitive],
) -> CoreStrategy {
    let initiator_nets = ctx.token_deltas.get(&ctx.initiator);
    let initiator_net_positive = initiator_nets
        .map(|m| m.values().any(|n| *n > I256::ZERO))
        .unwrap_or(false);
    let initiator_exchanges = primitives
        .iter()
        .filter(|p| {
            p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&ctx.initiator)
        })
        .count();
    let exchange_count_raw = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    let exchange_count_eff = collapsed_exchange_count(primitives, exchange_count_raw);
    let has_mint = primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);

    // Route cycle in *ordered exchange legs* is common for aggregator settlement (WETH→X→WETH
    // through pools) and is not arbitrage without initiator-level or flash/MEV structure.
    let has_route_cycle = || {
        if route.is_empty() {
            return false;
        }
        let as_input: std::collections::HashSet<_> = route.iter().map(|s| s.input_asset).collect();
        let as_output: std::collections::HashSet<_> =
            route.iter().map(|s| s.output_asset).collect();
        !as_input.is_disjoint(&as_output)
    };

    let initiator_same_asset_cycle = initiator_nets.map_or(false, |nets| {
        let in_assets: std::collections::HashSet<_> = nets
            .iter()
            .filter(|(_, n)| **n < I256::ZERO)
            .map(|(a, _)| *a)
            .collect();
        let out_assets: std::collections::HashSet<_> = nets
            .iter()
            .filter(|(_, n)| **n > I256::ZERO)
            .map(|(a, _)| *a)
            .collect();
        !in_assets.is_disjoint(&out_assets)
    });

    if has_route_cycle() {
        let relay_routed = initiator_exchanges == 0 && exchange_count_raw >= 2 && !has_mint;
        if relay_routed && exchange_count_eff <= 1 {
            return CoreStrategy::Swap;
        }
        if relay_routed {
            return CoreStrategy::MultiHopTrade;
        }
        if initiator_same_asset_cycle
            || (initiator_exchanges >= 2 && initiator_net_positive)
            || (has_mint
                && exchange_count_raw >= 2
                && initiator_exchanges == 0
                && initiator_net_positive)
        {
            return CoreStrategy::Arbitrage;
        }
        return CoreStrategy::MultiHopTrade;
    }

    // Burn primitive has involved_addresses = [sender, ZERO]; only sender (first) can be "other".
    let burn_from_other = primitives.iter().any(|p| {
        p.kind == PrimitiveKind::Burn
            && p.involved_addresses
                .first()
                .map_or(false, |a| *a != ctx.initiator)
    });
    let is_relay = initiator_exchanges == 0 && exchange_count_raw >= 2;
    if burn_from_other && initiator_net_positive && !is_relay {
        return CoreStrategy::Liquidation;
    }

    if exchange_count_raw == 1 && route.len() <= 2 {
        return CoreStrategy::Swap;
    }
    // Multi-hop trade: more than one exchange in a non-cyclic route.
    if exchange_count_raw > 1 && !route.is_empty() {
        return CoreStrategy::MultiHopTrade;
    }

    let mint_to_initiator = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::Mint && p.involved_addresses.contains(&ctx.initiator));
    let burn_from_initiator = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::Burn && p.involved_addresses.contains(&ctx.initiator));
    let initiator_negative = initiator_nets
        .map(|m| m.values().any(|n| *n < I256::ZERO))
        .unwrap_or(false);
    let initiator_positive = initiator_nets
        .map(|m| m.values().any(|n| *n > I256::ZERO))
        .unwrap_or(false);

    if mint_to_initiator && initiator_positive && initiator_negative {
        return CoreStrategy::BorrowOnly;
    }
    if burn_from_initiator && initiator_negative {
        return CoreStrategy::RepayOnly;
    }

    let has_outflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetOutflow || p.kind == PrimitiveKind::Exchange);
    let has_inflow = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::SingleAssetInflow || p.kind == PrimitiveKind::Exchange);
    if exchange_count_raw == 0 && (has_outflow || has_inflow) {
        return CoreStrategy::TransferOnly;
    }

    CoreStrategy::Unknown
}
