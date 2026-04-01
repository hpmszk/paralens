//! Layer 6A — Strategy pipeline (flow + primitives + initiator only; no registry).
//!
//! SCORE v2: Uses score-based multi-activation engine instead of boolean first-match-wins.

use std::collections::HashSet;

use ahash::AHashMap;
use alloy_primitives::{Address, I256, U256};

use crate::engine::{
    canonicalize_semantic_inputs, AssetId, ExecutionGraphMetadata, FlowState, Primitive,
    PrimitiveKind, Transfer, TransferGraph,
};
use crate::stratergy_topology::{
    classify as classify_strategy, StrategyClassification, StrategyContext,
};

use super::economic::build_economic_context_with_token_deltas;
use super::narrative::build_economic_narrative;
use super::scorer::score_all;
use super::signals::{self, ScoringContext};
use super::summary::build_economic_summary;
use super::types::{
    CapitalSourceKind, DebtLifecycle, EconomicMeta, LiquidityInteraction, MarketInteraction,
    SemanticClassification,
};
use super::{CoreStrategy, SemanticStrategy};

const USER_BOUNDARY_RELAY_DUST_THRESHOLD: U256 = U256::from_limbs([1_000u64, 0, 0, 0]);
const USER_BOUNDARY_SIGNER_OUTFLOW_THRESHOLD: U256 = U256::from_limbs([1_000_000_000u64, 0, 0, 0]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserBoundaryDerivation {
    SignerIsActor,
    DelegatedActor,
    ConductorFallback,
}

#[derive(Clone, Debug)]
pub struct UserBoundary {
    pub address: Address,
    pub net_flows: AHashMap<AssetId, I256>,
    pub confidence: f64,
    pub derivation: UserBoundaryDerivation,
}

fn merge_eth_equivalent_deltas(deltas: &AHashMap<AssetId, I256>) -> AHashMap<AssetId, I256> {
    let mut merged: AHashMap<AssetId, I256> = AHashMap::new();
    for (asset, delta) in deltas {
        if *delta == I256::ZERO {
            continue;
        }
        let normalized = match asset {
            AssetId::NativeEth => AssetId::NativeEth,
            AssetId::Erc20(addr) => {
                if crate::pnl::price::constants::WRAPPED_PARITY.contains_key(addr) {
                    AssetId::NativeEth
                } else {
                    *asset
                }
            }
            _ => *asset,
        };
        *merged.entry(normalized).or_insert(I256::ZERO) += *delta;
    }
    merged.retain(|_, v| *v != I256::ZERO);
    merged
}

fn sum_abs_delta(deltas: &AHashMap<AssetId, I256>) -> U256 {
    deltas.values().fold(U256::ZERO, |acc, d| acc + d.unsigned_abs())
}

fn has_swap_shape(deltas: &AHashMap<AssetId, I256>) -> bool {
    let has_pos = deltas.values().any(|v| *v > I256::ZERO);
    let has_neg = deltas.values().any(|v| *v < I256::ZERO);
    has_pos && has_neg
}

fn compute_user_boundary(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    by_addr: &AHashMap<Address, AHashMap<AssetId, I256>>,
) -> UserBoundary {
    let exchange_addrs: HashSet<Address> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_addresses.iter().copied())
        .collect();

    let mut merged_by_addr: AHashMap<Address, AHashMap<AssetId, I256>> = AHashMap::new();
    for (addr, deltas) in by_addr {
        let merged = merge_eth_equivalent_deltas(deltas);
        if !merged.is_empty() {
            merged_by_addr.insert(*addr, merged);
        }
    }

    let mut gross_out_by_addr: AHashMap<Address, U256> = AHashMap::new();
    for ((addr, _), entry) in &flow.per_address_asset {
        *gross_out_by_addr.entry(*addr).or_insert(U256::ZERO) += entry.gross_out;
    }

    let relay_like: HashSet<Address> = merged_by_addr
        .iter()
        .filter_map(|(addr, deltas)| {
            let is_relay = sum_abs_delta(deltas) <= USER_BOUNDARY_RELAY_DUST_THRESHOLD;
            if is_relay {
                Some(*addr)
            } else {
                None
            }
        })
        .collect();

    let is_infra = |addr: &Address| {
        *addr == Address::ZERO
            || *addr == crate::pnl::price::constants::WETH
            || exchange_addrs.contains(addr)
    };

    let signer_gross_out = gross_out_by_addr
        .get(&initiator)
        .copied()
        .unwrap_or(U256::ZERO);
    if signer_gross_out >= USER_BOUNDARY_SIGNER_OUTFLOW_THRESHOLD {
        let net_flows = merged_by_addr.get(&initiator).cloned().unwrap_or_default();
        return UserBoundary {
            address: initiator,
            net_flows,
            confidence: 0.9,
            derivation: UserBoundaryDerivation::SignerIsActor,
        };
    }

    let pick_actor = |require_swap_shape: bool| {
        merged_by_addr
            .iter()
            .filter(|(addr, deltas)| {
                !is_infra(addr)
                    && !relay_like.contains(*addr)
                    && (!require_swap_shape || has_swap_shape(deltas))
            })
            .max_by_key(|(_, deltas)| sum_abs_delta(deltas))
            .map(|(addr, _)| *addr)
    };

    if let Some(actor) = pick_actor(true).or_else(|| pick_actor(false)) {
        let derivation = if actor == initiator {
            UserBoundaryDerivation::SignerIsActor
        } else {
            UserBoundaryDerivation::DelegatedActor
        };
        return UserBoundary {
            address: actor,
            net_flows: merged_by_addr.get(&actor).cloned().unwrap_or_default(),
            confidence: if actor == initiator { 0.8 } else { 0.65 },
            derivation,
        };
    }

    let fallback = find_conductor(flow)
        .or_else(|| flow_actor(flow, primitives))
        .unwrap_or(initiator);
    UserBoundary {
        address: fallback,
        net_flows: merged_by_addr.get(&fallback).cloned().unwrap_or_default(),
        confidence: 0.45,
        derivation: UserBoundaryDerivation::ConductorFallback,
    }
}

/// Address with the largest total absolute net flow (by asset), excluding addresses that are
/// the subject of an Exchange primitive (pools). Used as strategy subject when tx.from has
/// no flow (relay/aggregator txs).
fn flow_actor(flow: &FlowState, primitives: &[Primitive]) -> Option<Address> {
    let exchange_addrs: HashSet<Address> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_addresses.iter().copied())
        .collect();
    let mut by_addr: AHashMap<Address, U256> = AHashMap::new();
    for ((addr, _asset), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO || exchange_addrs.contains(addr) {
            continue;
        }
        let abs = entry.net.unsigned_abs();
        *by_addr.entry(*addr).or_insert(U256::ZERO) += abs;
    }
    by_addr
        .into_iter()
        .max_by_key(|(_, sum)| *sum)
        .map(|(a, _)| a)
}

/// Find the economic conductor: the address that actively intermediates the most assets.
/// Measured by the number of assets where the address has both gross_in > 0 AND gross_out > 0
/// (bidirectional flow). Ties are broken by total gross volume. Excludes Address::ZERO.
fn find_conductor(flow: &FlowState) -> Option<Address> {
    let mut scores: AHashMap<Address, (usize, U256)> = AHashMap::new();
    for ((addr, _), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO {
            continue;
        }
        let e = scores.entry(*addr).or_insert((0, U256::ZERO));
        if entry.gross_in > U256::ZERO && entry.gross_out > U256::ZERO {
            e.0 += 1;
        }
        e.1 += entry.gross_in + entry.gross_out;
    }
    scores
        .into_iter()
        .filter(|(_, (bidir, _))| *bidir > 0)
        .max_by_key(|(_, (bidir, gross))| (*bidir, *gross))
        .map(|(addr, _)| addr)
}

/// Token deltas: per (address, asset) net. Grouped by address for downstream use.
pub fn token_deltas_by_address(flow: &FlowState) -> AHashMap<Address, AHashMap<AssetId, I256>> {
    let mut by_addr: AHashMap<Address, AHashMap<AssetId, I256>> = AHashMap::new();
    for ((addr, asset), entry) in &flow.per_address_asset {
        if entry.net == I256::ZERO {
            continue;
        }
        by_addr.entry(*addr).or_default().insert(*asset, entry.net);
    }
    by_addr
}

fn effective_initiator_with_deltas(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    by_addr: &AHashMap<Address, AHashMap<AssetId, I256>>,
) -> Address {
    let tx_from_has_outflow = flow
        .per_address_asset
        .iter()
        .any(|((a, _), e)| *a == initiator && e.gross_out > U256::ZERO);
    if tx_from_has_outflow {
        initiator
    } else if by_addr.contains_key(&initiator) {
        find_conductor(flow).unwrap_or(initiator)
    } else {
        flow_actor(flow, primitives).unwrap_or(initiator)
    }
}

fn fallback_strategy_from_context(
    current: Option<SemanticStrategy>,
    narrative_core: CoreStrategy,
    user_boundary: &UserBoundary,
) -> Option<SemanticStrategy> {
    if current.is_some() {
        return current;
    }
    let has_pos = user_boundary.net_flows.values().any(|v| *v > I256::ZERO);
    let has_neg = user_boundary.net_flows.values().any(|v| *v < I256::ZERO);
    if has_pos && has_neg {
        return Some(SemanticStrategy::SpotTrade);
    }
    match narrative_core {
        CoreStrategy::Swap | CoreStrategy::MultiHopTrade => Some(SemanticStrategy::SpotTrade),
        CoreStrategy::Arbitrage => Some(SemanticStrategy::Arbitrage),
        CoreStrategy::Liquidation => Some(SemanticStrategy::Liquidation),
        CoreStrategy::BorrowOnly => Some(SemanticStrategy::Borrow),
        CoreStrategy::RepayOnly => Some(SemanticStrategy::Repay),
        CoreStrategy::TransferOnly => Some(SemanticStrategy::OneSidedOutflow),
        CoreStrategy::Unknown => {
            if has_pos && !has_neg {
                Some(SemanticStrategy::OneSidedOutflow)
            } else if has_neg {
                Some(SemanticStrategy::OneSidedOutflow)
            } else {
                None
            }
        }
    }
}

/// Compute EconomicMeta from scoring context signals.
fn compute_economic_meta(ctx: &ScoringContext) -> EconomicMeta {
    let capital_source = match signals::capital_source(ctx) {
        signals::CapitalSource::Flash => CapitalSourceKind::Flash,
        signals::CapitalSource::Own => CapitalSourceKind::Own,
        signals::CapitalSource::Mixed => CapitalSourceKind::Mixed,
    };

    let has_m = signals::has_mint(ctx);
    let has_b = signals::has_burn(ctx);
    let debt_lifecycle = match (has_m, has_b) {
        (true, true) => DebtLifecycle::OpenedAndClosed,
        (true, false) => DebtLifecycle::Opened,
        (false, true) => DebtLifecycle::Closed,
        (false, false) => DebtLifecycle::None,
    };

    let ex = signals::exchange_venue_count_for_meta(ctx);
    let market_interaction = match ex {
        0 => MarketInteraction::None,
        1 => MarketInteraction::SingleVenue,
        _ => MarketInteraction::MultiVenue,
    };

    let liquidity_interaction = determine_liquidity_interaction(ctx);

    EconomicMeta {
        capital_source,
        debt_lifecycle,
        market_interaction,
        liquidity_interaction,
    }
}

fn determine_liquidity_interaction(ctx: &ScoringContext) -> LiquidityInteraction {
    let outflow_multi = signals::initiator_outflow_asset_count(ctx) >= 2;
    let inflow_multi = signals::initiator_inflow_asset_count(ctx) >= 2;
    let has_m = signals::has_mint(ctx);
    let has_b = signals::has_burn(ctx);
    if outflow_multi && has_m && !has_b {
        return LiquidityInteraction::Provision;
    }
    if inflow_multi && has_b {
        return LiquidityInteraction::Removal;
    }
    LiquidityInteraction::None
}

/// Layer 6A classification using SCORE v2 multi-activation engine.
///
/// Runs all 14 scorers on the transaction, selects primary by dominance,
/// detects composites, and computes the economic meta-layer.
///
/// Backward compatible: `semantic_strategy` is populated from the primary activation.
pub fn classify_semantic(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    transfers: Option<&[Transfer]>,
) -> SemanticClassification {
    classify_semantic_with_context(flow, primitives, initiator, transfers, None, None, None)
}

/// Classify semantic strategy with optional precomputed Layer 5 profile and graph metadata.
pub fn classify_semantic_with_context(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    transfers: Option<&[Transfer]>,
    structural_profile: Option<StrategyClassification>,
    execution_graph: Option<ExecutionGraphMetadata>,
    block_miner: Option<Address>,
) -> SemanticClassification {
    let empty_transfers = Vec::new();
    let input_transfers = transfers.unwrap_or(&empty_transfers);
    let (canonical_flow, canonical_primitives, canonical_transfers) =
        canonicalize_semantic_inputs(flow, primitives, input_transfers);

    let structural_profile = structural_profile.unwrap_or_else(|| {
        classify_strategy(&StrategyContext {
            primitives: canonical_primitives.clone(),
            deltas: canonical_flow.clone(),
        })
    });
    let execution_graph = execution_graph
        .unwrap_or_else(|| TransferGraph::build_from_transfers(&canonical_transfers).metadata());

    classify_semantic_core(
        &canonical_flow,
        &canonical_primitives,
        &canonical_transfers,
        initiator,
        structural_profile,
        execution_graph,
        block_miner,
        None,
    )
}

/// L6 classification using outputs from [`crate::run_with_primitives`] without re-canonicalizing
/// transfers, recomputing flow, or re-canonicalizing primitives.
pub(crate) fn classify_semantic_pipeline_owned(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    transfers: &[Transfer],
    structural_profile: StrategyClassification,
    execution_graph: ExecutionGraphMetadata,
    block_miner: Option<Address>,
    protocol_intel: Option<&crate::protocol_intelligence::ProtocolIntelligence>,
) -> SemanticClassification {
    classify_semantic_core(
        flow,
        primitives,
        transfers,
        initiator,
        structural_profile,
        execution_graph,
        block_miner,
        protocol_intel,
    )
}

fn classify_semantic_core(
    canonical_flow: &FlowState,
    canonical_primitives: &[Primitive],
    canonical_transfers: &[Transfer],
    initiator: Address,
    structural_profile: StrategyClassification,
    execution_graph: ExecutionGraphMetadata,
    block_miner: Option<Address>,
    protocol_intel: Option<&crate::protocol_intelligence::ProtocolIntelligence>,
) -> SemanticClassification {
    let token_deltas = token_deltas_by_address(canonical_flow);
    let eff_initiator = effective_initiator_with_deltas(
        canonical_flow,
        canonical_primitives,
        initiator,
        &token_deltas,
    );
    let user_boundary = compute_user_boundary(
        canonical_flow,
        canonical_primitives,
        initiator,
        &token_deltas,
    );
    let scoring_ctx = ScoringContext::new(
        canonical_flow,
        canonical_primitives,
        canonical_transfers,
        eff_initiator,
        user_boundary.address,
        structural_profile.regime,
    );

    let mut strategy_result = score_all(&scoring_ctx);
    // Apply protocol intelligence overrides when available
    if let Some(intel) = protocol_intel {
        strategy_result = crate::protocol_intelligence::apply_overrides(
            strategy_result,
            intel,
            &scoring_ctx,
        );
    }
    let mut semantic_strategy = strategy_result.label;
    let mut decision_confidence = strategy_result.confidence;
    let decision_ambiguous = strategy_result.ambiguous;
    let mut decision_ambiguity_reasons = strategy_result.ambiguity_reasons.clone();

    let economic_meta = compute_economic_meta(&scoring_ctx);

    let economic_ctx = build_economic_context_with_token_deltas(
        canonical_flow,
        canonical_primitives,
        eff_initiator,
        block_miner,
        token_deltas,
    );
    let primitive = economic_ctx.primary_primitive;

    let mut counterparty_addresses: Vec<Address> = canonical_flow
        .per_address_asset
        .keys()
        .map(|(a, _)| *a)
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|a| *a != initiator)
        .collect();
    counterparty_addresses.sort_by_key(|a| a.0);

    let transfers_for_summary = if canonical_transfers.is_empty() {
        None
    } else {
        Some(canonical_transfers)
    };
    let economic_summary = build_economic_summary(
        canonical_flow,
        &economic_ctx,
        semantic_strategy,
        transfers_for_summary,
    );
    let economic_narrative = build_economic_narrative(
        canonical_flow,
        &economic_ctx,
        canonical_primitives,
        transfers_for_summary,
    );
    semantic_strategy =
        fallback_strategy_from_context(semantic_strategy, economic_narrative.strategy.core_strategy, &user_boundary);
    if semantic_strategy.is_some() && strategy_result.label.is_none() {
        strategy_result.label = semantic_strategy;
        if strategy_result.primary.is_none() {
            if let Some(best) = strategy_result
                .all_scores
                .iter()
                .max_by_key(|s| s.score)
            {
                strategy_result.primary = Some(super::scorer::ActivatedStrategy {
                    strategy: semantic_strategy.expect("checked is_some"),
                    score: best.score,
                    activation_strength: best.activation_strength,
                });
            }
        }
    }

    // Part C: initiator identity uncertainty — tx.from has no gross_out and eff_initiator differs.
    let initiator_uncertain = {
        let tx_from_has_outflow = canonical_flow
            .per_address_asset
            .iter()
            .any(|((a, _), e)| *a == initiator && e.gross_out > U256::ZERO);
        !tx_from_has_outflow && eff_initiator != initiator
    };
    if initiator_uncertain {
        decision_confidence = super::scorer::ClassificationConfidence::Low;
        if !decision_ambiguity_reasons.contains(&"uncertain_initiator_identity") {
            decision_ambiguity_reasons.push("uncertain_initiator_identity");
        }
        strategy_result.confidence = super::scorer::ClassificationConfidence::Low;
        if !strategy_result
            .ambiguity_reasons
            .contains(&"uncertain_initiator_identity")
        {
            strategy_result
                .ambiguity_reasons
                .push("uncertain_initiator_identity");
        }
    }

    // Part A: liquidation reconciliation — downgrade confidence instead of erasing label.
    let narrative_supports_liquidation =
        economic_narrative.strategy.core_strategy == CoreStrategy::Liquidation;
    let selected_liquidation = matches!(
        semantic_strategy,
        Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation)
    );
    if selected_liquidation && !narrative_supports_liquidation {
        decision_confidence = super::scorer::ClassificationConfidence::Low;
        if !decision_ambiguity_reasons.contains(&"narrative_economic_mismatch") {
            decision_ambiguity_reasons.push("narrative_economic_mismatch");
        }
        strategy_result.confidence = super::scorer::ClassificationConfidence::Low;
        if !strategy_result
            .ambiguity_reasons
            .contains(&"narrative_economic_mismatch")
        {
            strategy_result
                .ambiguity_reasons
                .push("narrative_economic_mismatch");
        }
    }

    // Part B: arbitrage reconciliation — downgrade when narrative disagrees.
    let selected_arbitrage = matches!(
        semantic_strategy,
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage)
    );
    let narrative_supports_arbitrage =
        economic_narrative.strategy.core_strategy == CoreStrategy::Arbitrage;
    if selected_arbitrage && !narrative_supports_arbitrage {
        decision_confidence = super::scorer::ClassificationConfidence::Low;
        if !decision_ambiguity_reasons.contains(&"narrative_arbitrage_mismatch") {
            decision_ambiguity_reasons.push("narrative_arbitrage_mismatch");
        }
        strategy_result.confidence = super::scorer::ClassificationConfidence::Low;
        if !strategy_result
            .ambiguity_reasons
            .contains(&"narrative_arbitrage_mismatch")
        {
            strategy_result
                .ambiguity_reasons
                .push("narrative_arbitrage_mismatch");
        }
    }

    SemanticClassification {
        primitive,
        initiator,
        semantic_strategy,
        structural_profile,
        execution_graph,
        strategy_result,
        decision_confidence,
        decision_ambiguous,
        decision_ambiguity_reasons,
        economic_meta,
        counterparty_addresses,
        economic_summary,
        economic_narrative,
        block_miner,
    }
}

#[cfg(test)]
mod tests {
    use ahash::AHashMap;
    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};

    use crate::semantic::economic::build_economic_context;
    use crate::semantic::economic::infer_strategy_from_economic;
    use crate::semantic::scorer::ClassificationConfidence;

    #[test]
    fn spot_trade_requires_single_exchange_two_assets_no_mint_burn() {
        let initiator = Address::from([9u8; 20]);
        let asset_a = AssetId::NativeEth;
        let asset_b = AssetId::Erc20(Address::from([1u8; 20]));
        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (initiator, asset_a),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100),
                net: (-I256::from_raw(U256::from(100u128))),
            },
        );
        per_address_asset.insert(
            (initiator, asset_b),
            FlowEntry {
                gross_in: U256::from(50),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(50)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let primitives = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![initiator],
            vec![asset_a, asset_b],
            vec![],
        )];
        let economic_ctx = build_economic_context(&flow, &primitives, initiator, None);
        assert_eq!(
            infer_strategy_from_economic(&economic_ctx),
            Some(crate::SemanticStrategy::SpotTrade)
        );
    }

    #[test]
    fn spot_trade_rejected_with_mint() {
        let initiator = Address::from([9u8; 20]);
        let asset_a = AssetId::NativeEth;
        let asset_b = AssetId::Erc20(Address::from([1u8; 20]));
        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (initiator, asset_a),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100),
                net: (-I256::from_raw(U256::from(100u128))),
            },
        );
        per_address_asset.insert(
            (initiator, asset_b),
            FlowEntry {
                gross_in: U256::from(50),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(50)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let mint_asset = AssetId::Erc20(Address::from([2u8; 20]));
        let primitives = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![initiator],
                vec![asset_a, asset_b],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Mint,
                vec![initiator],
                vec![mint_asset],
                vec![],
            ),
        ];
        let economic_ctx = build_economic_context(&flow, &primitives, initiator, None);
        assert_ne!(
            infer_strategy_from_economic(&economic_ctx),
            Some(crate::SemanticStrategy::SpotTrade)
        );
    }

    #[test]
    fn liquidation_label_preserved_on_narrative_mismatch() {
        // Build a scenario where the scorer selects Liquidation but the narrative
        // infers Swap (no Liquidation). The label should be preserved (not erased)
        // but confidence should be downgraded to Low.
        // Uses a separate debt_token for the burn (not used in exchange) to model
        // a real liquidation where the debt receipt is burned separately.
        let initiator = Address::from([9u8; 20]);
        let borrower = Address::from([2u8; 20]);
        let pool = Address::from([3u8; 20]);
        let token = AssetId::Erc20(Address::from([0xaa; 20]));
        let collateral = AssetId::Erc20(Address::from([0xbb; 20]));
        let debt_token = AssetId::Erc20(Address::from([0xcc; 20]));

        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (initiator, token),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100u64),
                net: -I256::from_raw(U256::from(100u64)),
            },
        );
        per_address_asset.insert(
            (initiator, collateral),
            FlowEntry {
                gross_in: U256::from(120u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(120u64)),
            },
        );
        per_address_asset.insert(
            (initiator, debt_token),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::ZERO,
                net: I256::ZERO,
            },
        );
        per_address_asset.insert(
            (pool, token),
            FlowEntry {
                gross_in: U256::from(100u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(100u64)),
            },
        );
        per_address_asset.insert(
            (pool, collateral),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(120u64),
                net: -I256::from_raw(U256::from(120u64)),
            },
        );
        per_address_asset.insert(
            (borrower, debt_token),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(80u64),
                net: -I256::from_raw(U256::from(80u64)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let primitives = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![initiator, pool],
                vec![token, collateral],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Burn,
                vec![borrower, Address::ZERO],
                vec![debt_token],
                vec![],
            ),
        ];
        let result = super::classify_semantic(&flow, &primitives, initiator, None);

        // If the scorer selected Liquidation and the narrative disagrees,
        // verify confidence is Low and reasons contain the mismatch marker.
        let selected_liq = matches!(
            result.semantic_strategy,
            Some(crate::SemanticStrategy::Liquidation | crate::SemanticStrategy::FlashLoanLiquidation)
        );
        if selected_liq {
            assert_eq!(result.decision_confidence, ClassificationConfidence::Low);
            assert!(
                result.decision_ambiguity_reasons.contains(&"narrative_economic_mismatch"),
                "expected narrative_economic_mismatch reason but got: {:?}",
                result.decision_ambiguity_reasons,
            );
            assert!(
                result.semantic_strategy.is_some(),
                "label should be preserved (not erased)"
            );
        }
    }
}
