//! Layer 6A — Economic causal narrative builder (registry-free).
//!
//! Builds EconomicNarrative from flow, economic context, and primitives.
//! Each dimension (funding, route, profit, capital, supply, core strategy) is computed independently.

use alloy_primitives::{Address, I256, U256};

use crate::engine::{AssetId, AssetSortKey, FlowState, Primitive, PrimitiveKind, Transfer};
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

    let profit_actor: &ahash::AHashMap<AssetId, I256> = if initiator_has_profit {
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

                let proposer_native_in = ctx.block_miner == Some(*addr)
                    && nets
                        .get(&AssetId::NativeEth)
                        .map_or(false, |n| *n > I256::ZERO);

                let role = if proposer_native_in {
                    CounterpartyRole::BlockProposer
                } else if token_contract_addrs.contains(addr) {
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
            let mut best_nets: Option<&ahash::AHashMap<AssetId, I256>> = None;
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
    profit.sort_by_key(|p| AssetSortKey::from_asset(&p.asset));
    profit
}

/// Flash loan: initiator has I(a) > 0 and O(a) > 0 for some asset a (round-trip); borrow origin ≠ initiator (Mint or round-trip primitive).
/// Net in that asset may be positive (profitable flash arbitrage: borrow X, repay X+ε, profit elsewhere or in same asset).
/// When `transfers` is provided, borrowed/repaid are computed from lender↔initiator transfer pairs (pairwise); otherwise from flow gross in/out.
fn infer_funding_strategy(
    flow: &FlowState,
    ctx: &EconomicContext<'_>,
    transfers: Option<&[Transfer]>,
) -> FundingStrategy {
    dbg!(flow,ctx,transfers);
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
    dbg!(&round_trip_assets);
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

    // Borrow origin must be transfer-backed: same lender sends the asset to initiator and is
    // repaid later in execution. Structural round-trip/mint evidence alone can appear in
    // non-flash paths and is therefore not sufficient for flash attribution.
    let has_explicit_flash_evidence = |asset: AssetId| {
        transfers.is_some_and(|t| pairwise_flash_amounts(t, initiator, asset).is_some())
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

/// From transfers: for asset A, find lender L with L→initiator and initiator→L; return
/// (borrowed, repaid) for the dominant such pair (max borrowed with repaid >= borrowed).
/// Enforces causal ordering: borrow transfer must occur before repayment transfer.
fn pairwise_flash_amounts(
    transfers: &[Transfer],
    initiator: alloy_primitives::Address,
    asset: AssetId,
) -> Option<(U256, U256)> {
    use std::collections::HashMap;
    type Addr = alloy_primitives::Address;
    let mut in_from: HashMap<Addr, (U256, u32)> = HashMap::new();
    let mut out_to: HashMap<Addr, (U256, u32)> = HashMap::new();
    for t in transfers {
        if t.asset != asset {
            continue;
        }
        if t.to == initiator {
            let e = in_from.entry(t.from).or_insert((U256::ZERO, u32::MAX));
            e.0 += t.amount;
            e.1 = e.1.min(t.execution_index);
        }
        if t.from == initiator {
            let e = out_to.entry(t.to).or_insert((U256::ZERO, 0));
            e.0 += t.amount;
            e.1 = e.1.max(t.execution_index);
        }
    }
    let mut best: Option<(U256, U256)> = None;
    for (lender, (borrowed, borrow_idx)) in &in_from {
        if let Some((repaid, repay_idx)) = out_to.get(lender) {
            if *repaid >= *borrowed && *repay_idx > *borrow_idx {
                if best.map(|(b, _)| *borrowed > b).unwrap_or(true) {
                    best = Some((*borrowed, *repaid));
                }
            }
        }
    }
    best
}

fn has_directed_route_cycle(route: &[RouteStep]) -> bool {
    use std::collections::{HashMap, HashSet, VecDeque};

    let mut adj: HashMap<AssetId, Vec<AssetId>> = HashMap::new();
    for step in route {
        if step.input_asset != step.output_asset {
            adj.entry(step.input_asset).or_default().push(step.output_asset);
        }
    }
    if adj.is_empty() {
        return false;
    }

    let all_nodes: HashSet<AssetId> = adj
        .keys()
        .chain(adj.values().flatten())
        .copied()
        .collect();
    for start in &all_nodes {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        if let Some(neighbors) = adj.get(start) {
            for n in neighbors {
                queue.push_back(*n);
            }
        }
        while let Some(node) = queue.pop_front() {
            if node == *start {
                return true;
            }
            if visited.insert(node) {
                if let Some(neighbors) = adj.get(&node) {
                    for n in neighbors {
                        queue.push_back(*n);
                    }
                }
            }
        }
    }
    false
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
    let has_route_cycle = || has_directed_route_cycle(route);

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

    // Pure transfer-style core: no exchanges, but initiator has any net in/out position,
    // or the primitive layer detected explicit multi-asset one-sided transfer behavior.
    let has_multi_asset_transfer = primitives.iter().any(|p| {
        matches!(
            p.kind,
            PrimitiveKind::MultiAssetInflow | PrimitiveKind::MultiAssetOutflow
        )
    });
    if exchange_count_raw == 0
        && (initiator_positive || initiator_negative || has_multi_asset_transfer)
    {
        return CoreStrategy::TransferOnly;
    }

    CoreStrategy::Unknown
}

#[cfg(test)]
mod tests {
    use ahash::AHashMap;
    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind, Transfer};

    use super::*;

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    #[test]
    fn directed_cycle_requires_return_path_not_asset_overlap() {
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        let c = AssetId::Erc20(addr(0xbb));
        let linear = vec![
            RouteStep {
                input_asset: a,
                output_asset: b,
            },
            RouteStep {
                input_asset: b,
                output_asset: c,
            },
        ];
        assert!(!has_directed_route_cycle(&linear));

        let cyc = vec![
            RouteStep {
                input_asset: a,
                output_asset: b,
            },
            RouteStep {
                input_asset: b,
                output_asset: a,
            },
        ];
        assert!(has_directed_route_cycle(&cyc));
    }

    #[test]
    fn multihop_with_overlap_not_classified_as_arbitrage() {
        let initiator = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        let c = AssetId::Erc20(addr(0xbb));

        let route = vec![
            RouteStep {
                input_asset: a,
                output_asset: b,
            },
            RouteStep {
                input_asset: b,
                output_asset: c,
            },
        ];

        let primitives = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![initiator, pool1], vec![a, b], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![initiator, pool2], vec![b, c], vec![]),
        ];

        let mut token_deltas = AHashMap::new();
        let mut initiator_nets = AHashMap::new();
        initiator_nets.insert(a, -I256::from_raw(U256::from(100u64)));
        initiator_nets.insert(c, I256::from_raw(U256::from(105u64)));
        token_deltas.insert(initiator, initiator_nets);

        let ctx = EconomicContext {
            primary_primitive: PrimitiveKind::Exchange,
            primitives: &primitives,
            token_deltas,
            mints: vec![],
            burns: vec![],
            initiator,
            block_miner: None,
        };

        let core = infer_core_strategy(&route, &ctx, &primitives);
        assert_eq!(core, CoreStrategy::MultiHopTrade);
    }

    #[test]
    fn funding_requires_transfer_backed_lender_pair() {
        let initiator = addr(1);
        let lender = addr(7);
        let token = AssetId::Erc20(addr(0xaa));

        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (initiator, token),
            FlowEntry {
                gross_in: U256::from(1_000u64),
                gross_out: U256::from(1_001u64),
                net: -I256::from_raw(U256::from(1u64)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let primitives = vec![Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![initiator, lender],
            vec![token],
            vec![],
        )];
        let ctx = crate::semantic::economic::build_economic_context(&flow, &primitives, initiator, None);

        assert_eq!(infer_funding_strategy(&flow, &ctx, None), FundingStrategy::PreFunded);

        let transfers = vec![
            Transfer {
                transfer_id: 1,
                from: lender,
                to: initiator,
                asset: token,
                amount: U256::from(1_000u64),
                execution_index: 0,
                call_depth: 0,
            },
            Transfer {
                transfer_id: 2,
                from: initiator,
                to: lender,
                asset: token,
                amount: U256::from(1_001u64),
                execution_index: 2,
                call_depth: 0,
            },
        ];
        assert_eq!(
            infer_funding_strategy(&flow, &ctx, Some(&transfers)),
            FundingStrategy::FlashLoan {
                asset: token,
                borrowed: U256::from(1_000u64),
                repaid: U256::from(1_001u64),
                fee: U256::from(1u64),
            }
        );
    }
}
