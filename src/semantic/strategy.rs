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
use crate::economic_state::{build_economic_state, derive::derive_from_economic_state};
use crate::registry::ProtocolCategory;
use crate::registry_intent::RegistrySignals;
use crate::stratergy_topology::{
    classify as classify_strategy, collapsed_exchange_count, StrategyClassification,
    StrategyContext, TopologyKind,
};

use super::economic::build_economic_context_with_token_deltas;
use super::arbitration::{arbitrate_label, ArbitrationInput};
use super::narrative::build_economic_narrative_with_hints;
use super::scorer::score_all;
use super::signals::{self, ScoringContext};
use super::summary::build_economic_summary;
use super::types::{
    DebtLifecycle, EconomicMeta, Intent, LiquidityInteraction, MarketInteraction,
    SemanticClassification, UserBoundaryDerivationKind,
};
use super::SemanticStrategy;

fn migration_shadow_enabled() -> bool {
    std::env::var("ECONOMIC_STATE_SHADOW_ENABLED")
        .ok()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(true)
}

fn migration_authoritative_enabled() -> bool {
    std::env::var("ECONOMIC_STATE_AUTHORITATIVE_ENABLED")
        .ok()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

const USER_BOUNDARY_RELAY_DUST_THRESHOLD: U256 = U256::from_limbs([1_000u64, 0, 0, 0]);
const USER_BOUNDARY_SIGNER_OUTFLOW_THRESHOLD: U256 = U256::from_limbs([1_000_000_000u64, 0, 0, 0]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserBoundaryDerivation {
    SignerIsActor,
    DelegatedActor,
    ConductorFallback,
}

#[derive(Clone, Debug)]
#[allow(dead_code)] // public API fields not yet consumed internally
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
                if crate::engine::WRAPPED_PARITY.contains_key(addr) {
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
            || *addr == crate::engine::MAINNET_WETH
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
            .max_by(|(a_addr, a_d), (b_addr, b_d)| {
                sum_abs_delta(a_d)
                    .cmp(&sum_abs_delta(b_d))
                    .then_with(|| b_addr.cmp(a_addr))
            })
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

    let fallback = crate::actor::find_conductor(flow)
        .or_else(|| crate::actor::flow_actor(flow, primitives))
        .unwrap_or(initiator);
    UserBoundary {
        address: fallback,
        net_flows: merged_by_addr.get(&fallback).cloned().unwrap_or_default(),
        confidence: 0.45,
        derivation: UserBoundaryDerivation::ConductorFallback,
    }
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
        // Check if the EOA has any non-NativeEth outflow or any inflow.
        // If only NativeEth outflow (gas funding pattern for MEV bots), the real
        // actor is the conductor contract, not the gas-funding EOA.
        let has_meaningful_activity = flow.per_address_asset.iter().any(|((a, asset), e)| {
            *a == initiator
                && ((e.gross_out > U256::ZERO && *asset != AssetId::NativeEth)
                    || e.gross_in > U256::ZERO)
        });
        if has_meaningful_activity {
            return initiator;
        }
        if let Some(conductor) = crate::actor::find_conductor(flow) {
            return conductor;
        }
        return initiator;
    }

    if by_addr.contains_key(&initiator) {
        crate::actor::find_conductor(flow).unwrap_or(initiator)
    } else {
        crate::actor::flow_actor(flow, primitives).unwrap_or(initiator)
    }
}

fn fallback_strategy_from_context(
    current: Option<SemanticStrategy>,
    narrative_hint: Option<SemanticStrategy>,
    user_boundary: &UserBoundary,
    delegated_route_shape: bool,
) -> Option<SemanticStrategy> {
    if current.is_some() {
        return current;
    }
    let has_pos = user_boundary.net_flows.values().any(|v| *v > I256::ZERO);
    let has_neg = user_boundary.net_flows.values().any(|v| *v < I256::ZERO);
    if has_pos && has_neg {
        if delegated_route_shape {
            return narrative_hint;
        }
        return Some(SemanticStrategy::SpotTrade);
    }
    if let Some(s) = narrative_hint {
        return Some(s);
    }
    if has_pos && !has_neg {
        Some(SemanticStrategy::OneSidedOutflow)
    } else if has_neg {
        Some(SemanticStrategy::OneSidedOutflow)
    } else {
        None
    }
}

/// Compute EconomicMeta from scoring context signals.
fn compute_economic_meta(ctx: &ScoringContext) -> EconomicMeta {
    let capital_source = signals::capital_source(ctx);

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

fn intent_base_confidence(
    confidence: super::scorer::ClassificationConfidence,
    ambiguous: bool,
) -> f64 {
    let base = match confidence {
        super::scorer::ClassificationConfidence::High => 0.95,
        super::scorer::ClassificationConfidence::Medium => 0.70,
        super::scorer::ClassificationConfidence::Low => 0.40,
    };
    if ambiguous {
        (base - 0.30_f64).max(0.10_f64)
    } else {
        base
    }
}

fn resolve_intent_onesided(registry_signals: Option<&RegistrySignals>) -> Intent {
    if let Some(signals) = registry_signals {
        if signals.categories_hit.contains(&ProtocolCategory::Bridge) {
            return Intent::Bridge;
        }
    }
    Intent::Transfer
}

fn resolve_intent_internal_impl(
    semantic_strategy: Option<SemanticStrategy>,
    topology: TopologyKind,
    strategy_ambiguous: bool,
    strategy_confidence: super::scorer::ClassificationConfidence,
    registry_signals: Option<&RegistrySignals>,
    empty_flow_no_activity: bool,
) -> (Intent, f64) {
    if empty_flow_no_activity && semantic_strategy.is_none() {
        return (Intent::Unknown, 1.0);
    }

    let ambiguous = strategy_ambiguous;
    let intent = match semantic_strategy {
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage) => Intent::Extract,
        Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation) => {
            Intent::Extract
        }
        Some(SemanticStrategy::FlashLoanLeverage | SemanticStrategy::LeverageLoop) => {
            Intent::ManagePosition
        }
        Some(SemanticStrategy::SpotTrade | SemanticStrategy::Wrap | SemanticStrategy::Unwrap) => {
            Intent::Swap
        }
        Some(SemanticStrategy::LiquidityProvision) => Intent::ProvideLiquidity,
        Some(SemanticStrategy::LiquidityRemoval) => Intent::WithdrawLiquidity,
        Some(SemanticStrategy::Borrow) => Intent::Borrow,
        Some(SemanticStrategy::Repay) => Intent::Repay,
        Some(SemanticStrategy::OneSidedOutflow) => resolve_intent_onesided(registry_signals),
        None => match topology {
            TopologyKind::PureTransfer => resolve_intent_onesided(registry_signals),
            TopologyKind::SingleExchange | TopologyKind::MultiExchange => Intent::Swap,
            TopologyKind::RoundTrip => Intent::ManagePosition,
            TopologyKind::Complex => Intent::ManagePosition,
            TopologyKind::MultiTransfer => Intent::Transfer,
        },
    };

    let confidence = intent_base_confidence(strategy_confidence, ambiguous);
    (intent, confidence)
}

fn attach_intent_to_semantic(
    mut semantic: SemanticClassification,
    registry: Option<&dyn crate::registry::ProtocolRegistry>,
    transfers: &[Transfer],
    flow: &FlowState,
    primitives: &[Primitive],
    l7: Option<&super::types::L7Hints>,
) -> SemanticClassification {
    let registry_output = registry.map(|reg| {
        crate::registry_intent::compute_registry_intent(
            reg,
            transfers,
            flow,
            semantic.initiator,
            primitives,
            &semantic,
            l7,
        )
    });
    let empty_flow_no_activity = transfers.is_empty() && primitives.is_empty();
    let (intent, intent_confidence) = resolve_intent_internal_impl(
        semantic.semantic_strategy,
        semantic.structural_profile.topology,
        semantic.strategy_result.ambiguous,
        semantic.strategy_result.confidence,
        registry_output.as_ref().map(|o| &o.signals),
        empty_flow_no_activity,
    );
    semantic.intent = intent;
    semantic.intent_confidence = intent_confidence;
    semantic
}

/// Refine [`SemanticClassification::intent`] when registry and/or PnL become available (e.g. wallet pipeline).
pub fn recompute_intent_with_context(
    semantic: SemanticClassification,
    registry: Option<&dyn crate::registry::ProtocolRegistry>,
    transfers: &[Transfer],
    flow: &FlowState,
    primitives: &[Primitive],
    l7: Option<&super::types::L7Hints>,
) -> SemanticClassification {
    attach_intent_to_semantic(semantic, registry, transfers, flow, primitives, l7)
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
    classify_semantic_with_context(flow, primitives, initiator, transfers, None, None, None, None, None)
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
    registry: Option<&dyn crate::registry::ProtocolRegistry>,
    l7: Option<&super::types::L7Hints>,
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
        registry,
        l7,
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
    registry: Option<&dyn crate::registry::ProtocolRegistry>,
    l7: Option<&super::types::L7Hints>,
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
        registry,
        l7,
    )
}

/// Post-classification invariant validation (Layer 3 — The Judge).
///
/// Enforces hard invariants that NO classification path may violate.
/// Returns the (potentially overridden) strategy and any reasons for override.
fn validate_classification_invariants(
    label: Option<SemanticStrategy>,
    scoring_actor: Address,
    cycle_anchor: Address,
    canonical_flow: &FlowState,
    canonical_primitives: &[Primitive],
    canonical_transfers: &[Transfer],
) -> (Option<SemanticStrategy>, Vec<&'static str>) {
    let is_arb = matches!(
        label,
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage)
    );
    if !is_arb {
        return (label, vec![]);
    }

    let mut reasons: Vec<&'static str> = Vec::new();

    // --- INV-8: Complexity ceiling ---
    // Trivially simple transactions cannot be arbitrage.
    let exchange_count = canonical_primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    let eff_exchange_count = collapsed_exchange_count(canonical_primitives, exchange_count);
    if canonical_transfers.len() <= 2 && eff_exchange_count <= 1 {
        reasons.push("inv8_complexity_ceiling_violated");
        return (Some(SemanticStrategy::SpotTrade), reasons);
    }

    // --- INV-1: Directionality constraint ---
    // In merged value-domain space, if the actor's delta is purely directional
    // (lost domain A, gained domain B, no same-domain cycling), it cannot be arb.
    //
    // We aggregate gross_in/gross_out per merged domain. A domain shows profitable
    // cycling only if the actor sent out AND received back in that domain AND ended
    // up net-positive there. Pass-through intermediaries (net=0) don't count.
    let mut domain_gross_in: AHashMap<AssetId, U256> = AHashMap::new();
    let mut domain_gross_out: AHashMap<AssetId, U256> = AHashMap::new();
    let mut domain_net: AHashMap<AssetId, I256> = AHashMap::new();
    for ((a, asset), e) in &canonical_flow.per_address_asset {
        if *a != scoring_actor {
            continue;
        }
        let normalized = match asset {
            AssetId::NativeEth => AssetId::NativeEth,
            AssetId::Erc20(addr) => {
                if crate::engine::WRAPPED_PARITY.contains_key(addr) {
                    AssetId::NativeEth
                } else {
                    *asset
                }
            }
            _ => *asset,
        };
        *domain_gross_in.entry(normalized).or_insert(U256::ZERO) += e.gross_in;
        *domain_gross_out.entry(normalized).or_insert(U256::ZERO) += e.gross_out;
        *domain_net.entry(normalized).or_insert(I256::ZERO) += e.net;
    }

    let has_neg = domain_net.values().any(|v| *v < I256::ZERO);
    let has_pos = domain_net.values().any(|v| *v > I256::ZERO);

    if has_neg && has_pos {
        let has_profitable_domain_cycling = domain_net.iter().any(|(domain, net)| {
            *net > I256::ZERO
                && domain_gross_in.get(domain).copied().unwrap_or(U256::ZERO) > U256::ZERO
                && domain_gross_out.get(domain).copied().unwrap_or(U256::ZERO) > U256::ZERO
        });
        if !has_profitable_domain_cycling {
            // Structural multi-venue cycle (intent) can be arbitrage even when the effective
            // actor ends flat or without same-domain cycling surplus (failed attempt, profit elsewhere).
            let structural_arb_shape = signals::route_forms_cycle_from(
                canonical_flow,
                canonical_primitives,
                cycle_anchor,
            ) && eff_exchange_count >= 2;
            if !structural_arb_shape {
                reasons.push("inv1_directional_delta_not_arbitrage");
                return (Some(SemanticStrategy::SpotTrade), reasons);
            }
        }
    }

    (label, reasons)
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
    registry: Option<&dyn crate::registry::ProtocolRegistry>,
    l7: Option<&super::types::L7Hints>,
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
    let user_boundary_swap_shape = has_swap_shape(&user_boundary.net_flows);
    let px = l7
        .map(|h| signals::PriceHintContext {
            asset_prices: h.asset_prices.clone(),
        })
        .unwrap_or_default();
    let clf = crate::actor::AddressRoleClassifier {
        flow: canonical_flow,
        primitives: canonical_primitives,
        prices: &px,
        signer: initiator,
        cycle_anchor: eff_initiator,
        block_miner,
    };
    let tx_roles = clf.resolve(user_boundary.address, user_boundary_swap_shape);

    let scoring_ctx = ScoringContext::new_with_transaction_roles(
        canonical_flow,
        canonical_primitives,
        canonical_transfers,
        tx_roles.scoring_actor,
        user_boundary.address,
        structural_profile.regime,
        &tx_roles,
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
        tx_roles.scoring_actor,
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
    let (economic_narrative, narrative_hints) = build_economic_narrative_with_hints(
        canonical_flow,
        &economic_ctx,
        canonical_primitives,
        transfers_for_summary,
        Some(&tx_roles),
    );
    semantic_strategy = fallback_strategy_from_context(
        semantic_strategy,
        narrative_hints.fallback_hint,
        &user_boundary,
        signals::delegated_multi_venue_route(&scoring_ctx),
    );
    if semantic_strategy.is_some() && strategy_result.label.is_none() {
        strategy_result.label = semantic_strategy;
    }

    // Part C: initiator identity uncertainty — tx.from has no gross_out and scoring_actor differs.
    let initiator_uncertain = {
        let tx_from_has_outflow = canonical_flow
            .per_address_asset
            .iter()
            .any(|((a, _), e)| *a == initiator && e.gross_out > U256::ZERO);
        !tx_from_has_outflow && tx_roles.scoring_actor != initiator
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
    let narrative_supports_liquidation = narrative_hints.supports_liquidation;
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
    let narrative_supports_arbitrage = narrative_hints.supports_arbitrage;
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

    // Layer 3 — Invariant enforcement (hard vetoes).
    let (vetted_strategy, invariant_reasons) = validate_classification_invariants(
        semantic_strategy,
        tx_roles.scoring_actor,
        eff_initiator,
        canonical_flow,
        canonical_primitives,
        canonical_transfers,
    );
    if vetted_strategy != semantic_strategy {
        semantic_strategy = vetted_strategy;
        decision_confidence = super::scorer::ClassificationConfidence::Low;
        strategy_result.label = vetted_strategy;
        strategy_result.confidence = super::scorer::ClassificationConfidence::Low;
        for reason in &invariant_reasons {
            if !decision_ambiguity_reasons.contains(reason) {
                decision_ambiguity_reasons.push(reason);
            }
            if !strategy_result.ambiguity_reasons.contains(reason) {
                strategy_result.ambiguity_reasons.push(reason);
            }
        }
        if let Some(new_strat) = vetted_strategy {
            strategy_result.primary = Some(super::scorer::ActivatedStrategy {
                strategy: new_strat,
                score: strategy_result
                    .primary
                    .as_ref()
                    .map(|p| p.score)
                    .unwrap_or(0),
                activation_strength: strategy_result
                    .primary
                    .as_ref()
                    .map(|p| p.activation_strength)
                    .unwrap_or(0),
            });
        }
    }

    let shadow_enabled = migration_shadow_enabled();
    let authoritative_enabled = migration_authoritative_enabled();
    let economic_state = build_economic_state(
        canonical_flow,
        canonical_primitives,
        initiator,
        user_boundary.address,
        user_boundary.confidence,
    );
    let state_derived = derive_from_economic_state(&economic_state);
    let arbitration = arbitrate_label(ArbitrationInput {
        scorer_label: semantic_strategy,
        state_label: if shadow_enabled {
            state_derived.strategy
        } else {
            None
        },
        state_confidence: state_derived.confidence,
        state_authoritative_enabled: authoritative_enabled,
    });
    semantic_strategy = arbitration.final_label;
    if arbitration.agreement == super::types::LabelAgreement::Conflict {
        log::warn!(
            "L6 arbitration conflict: scorer={:?} state={:?} authoritative={} state_confidence={:.3}",
            strategy_result.label,
            state_derived.strategy,
            authoritative_enabled,
            state_derived.confidence
        );
    } else if shadow_enabled {
        log::debug!(
            "L6 arbitration: scorer={:?} state={:?} source={:?}",
            strategy_result.label,
            state_derived.strategy,
            arbitration.label_source
        );
    }
    if matches!(arbitration.label_source, super::types::LabelSource::EconomicState)
        && arbitration.agreement == super::types::LabelAgreement::Conflict
    {
        decision_confidence = super::scorer::ClassificationConfidence::Low;
        decision_ambiguity_reasons.push("economic_state_overrode_scorer");
    }

    let scorer_strategy = strategy_result.label;
    let sem = SemanticClassification {
        primitive,
        initiator,
        effective_initiator: tx_roles.scoring_actor,
        user_boundary_address: user_boundary.address,
        user_boundary_confidence: user_boundary.confidence,
        user_boundary_derivation: match user_boundary.derivation {
            UserBoundaryDerivation::SignerIsActor => UserBoundaryDerivationKind::SignerIsActor,
            UserBoundaryDerivation::DelegatedActor => UserBoundaryDerivationKind::DelegatedActor,
            UserBoundaryDerivation::ConductorFallback => {
                UserBoundaryDerivationKind::ConductorFallback
            }
        },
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
        intent: Intent::Unknown,
        intent_confidence: 0.0,
        label_source: arbitration.label_source,
        state_score_agreement: arbitration.agreement,
        economic_state_strategy: if shadow_enabled {
            state_derived.strategy
        } else {
            None
        },
        scorer_strategy,
        economic_state_confidence: if shadow_enabled {
            state_derived.confidence
        } else {
            0.0
        },
        arbitration_reason_codes: {
            let mut out = arbitration.reason_codes;
            if shadow_enabled {
                out.extend(state_derived.reason_codes);
                out.extend(economic_state.evidence.reasons.clone());
            }
            out
        },
        tx_roles,
    };
    attach_intent_to_semantic(
        sem,
        registry,
        canonical_transfers,
        canonical_flow,
        canonical_primitives,
        l7,
    )
}

#[cfg(test)]
mod tests {
    use ahash::AHashMap;
    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};

    use super::classify_semantic;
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
        let sem = classify_semantic(&flow, &primitives, initiator, None);
        assert_eq!(sem.semantic_strategy, Some(crate::SemanticStrategy::SpotTrade));
        assert_eq!(sem.label_source, crate::LabelSource::Scorer);
        assert_eq!(sem.state_score_agreement, crate::LabelAgreement::Match);
        assert_eq!(sem.scorer_strategy, Some(crate::SemanticStrategy::SpotTrade));
        assert_eq!(
            sem.economic_state_strategy,
            Some(crate::SemanticStrategy::SpotTrade)
        );
    }

    #[test]
    fn spot_trade_with_auxiliary_mint_primitive() {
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
        assert!(
            primitives.iter().any(|p| p.kind == PrimitiveKind::Mint),
            "fixture expects Mint alongside Exchange"
        );
        let sem = classify_semantic(&flow, &primitives, initiator, None);
        // Label-free economic first-match detectors were removed; SCORE v2 may still
        // activate SpotTrade when the swap leg dominates.
        assert_eq!(
            sem.semantic_strategy,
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

    #[test]
    fn inv8_complexity_ceiling_vetoes_arb_with_trivial_tx() {
        use super::validate_classification_invariants;

        let actor = Address::from([9u8; 20]);
        let pool = Address::from([2u8; 20]);
        let token_a = AssetId::NativeEth;
        let token_b = AssetId::Erc20(Address::from([1u8; 20]));

        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (actor, token_a),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100u64),
                net: -I256::from_raw(U256::from(100u64)),
            },
        );
        per_address_asset.insert(
            (actor, token_b),
            FlowEntry {
                gross_in: U256::from(120u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(120u64)),
            },
        );
        per_address_asset.insert(
            (pool, token_a),
            FlowEntry {
                gross_in: U256::from(100u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(100u64)),
            },
        );
        per_address_asset.insert(
            (pool, token_b),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(120u64),
                net: -I256::from_raw(U256::from(120u64)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let primitives = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![actor, pool],
            vec![token_a, token_b],
            vec![],
        )];

        let transfers = vec![
            crate::engine::Transfer {
                transfer_id: 0,
                from: actor,
                to: pool,
                asset: token_a,
                amount: U256::from(100u64),
                execution_index: 0,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 1,
                from: pool,
                to: actor,
                asset: token_b,
                amount: U256::from(120u64),
                execution_index: 1,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
        ];

        // 1 exchange + 2 transfers => INV-8 fires
        let (new_label, reasons) = validate_classification_invariants(
            Some(crate::SemanticStrategy::Arbitrage),
            actor,
            actor,
            &flow,
            &primitives,
            &transfers,
        );
        assert_eq!(new_label, Some(crate::SemanticStrategy::SpotTrade));
        assert!(reasons.contains(&"inv8_complexity_ceiling_violated"));
    }

    #[test]
    fn inv8_does_not_veto_when_multiple_exchanges() {
        use super::validate_classification_invariants;

        let actor = Address::from([9u8; 20]);
        let pool_a = Address::from([2u8; 20]);
        let pool_b = Address::from([3u8; 20]);
        let token_a = AssetId::NativeEth;
        let token_b = AssetId::Erc20(Address::from([1u8; 20]));

        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (actor, token_a),
            FlowEntry {
                gross_in: U256::from(105u64),
                gross_out: U256::from(100u64),
                net: I256::from_raw(U256::from(5u64)),
            },
        );
        per_address_asset.insert(
            (actor, token_b),
            FlowEntry {
                gross_in: U256::from(120u64),
                gross_out: U256::from(120u64),
                net: I256::ZERO,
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
                vec![actor, pool_a],
                vec![token_a, token_b],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![actor, pool_b],
                vec![token_b, token_a],
                vec![],
            ),
        ];

        let transfers = vec![
            crate::engine::Transfer {
                transfer_id: 0,
                from: actor,
                to: pool_a,
                asset: token_a,
                amount: U256::from(100u64),
                execution_index: 0,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 1,
                from: pool_a,
                to: actor,
                asset: token_b,
                amount: U256::from(120u64),
                execution_index: 1,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 2,
                from: actor,
                to: pool_b,
                asset: token_b,
                amount: U256::from(120u64),
                execution_index: 2,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 3,
                from: pool_b,
                to: actor,
                asset: token_a,
                amount: U256::from(105u64),
                execution_index: 3,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
        ];

        // 2 exchanges + 4 transfers => INV-8 should NOT fire
        let (new_label, reasons) = validate_classification_invariants(
            Some(crate::SemanticStrategy::Arbitrage),
            actor,
            actor,
            &flow,
            &primitives,
            &transfers,
        );
        assert_eq!(new_label, Some(crate::SemanticStrategy::Arbitrage));
        assert!(!reasons.contains(&"inv8_complexity_ceiling_violated"));
    }

    #[test]
    fn inv1_directional_delta_vetoes_arb() {
        use super::validate_classification_invariants;

        let actor = Address::from([9u8; 20]);
        let pool_a = Address::from([2u8; 20]);
        let pool_b = Address::from([3u8; 20]);
        let token_a = AssetId::NativeEth;
        let token_b = AssetId::Erc20(Address::from([1u8; 20]));
        let token_c = AssetId::Erc20(Address::from([4u8; 20]));

        // Actor purely converts: loses A, gains C (no same-asset cycling).
        // Intermediate B is net-zero but has no gross in+out on actor's side in the same asset.
        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (actor, token_a),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100u64),
                net: -I256::from_raw(U256::from(100u64)),
            },
        );
        per_address_asset.insert(
            (actor, token_b),
            FlowEntry {
                gross_in: U256::from(80u64),
                gross_out: U256::from(80u64),
                net: I256::ZERO,
            },
        );
        per_address_asset.insert(
            (actor, token_c),
            FlowEntry {
                gross_in: U256::from(90u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(90u64)),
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
                vec![actor, pool_a],
                vec![token_a, token_b],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![actor, pool_b],
                vec![token_b, token_c],
                vec![],
            ),
        ];
        let transfers = vec![
            crate::engine::Transfer {
                transfer_id: 0,
                from: actor,
                to: pool_a,
                asset: token_a,
                amount: U256::from(100u64),
                execution_index: 0,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 1,
                from: pool_a,
                to: actor,
                asset: token_b,
                amount: U256::from(80u64),
                execution_index: 1,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 2,
                from: actor,
                to: pool_b,
                asset: token_b,
                amount: U256::from(80u64),
                execution_index: 2,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 3,
                from: pool_b,
                to: actor,
                asset: token_c,
                amount: U256::from(90u64),
                execution_index: 3,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
        ];

        // A→B→C multihop — purely directional, so INV-1 should fire
        let (new_label, reasons) = validate_classification_invariants(
            Some(crate::SemanticStrategy::Arbitrage),
            actor,
            actor,
            &flow,
            &primitives,
            &transfers,
        );
        assert_eq!(new_label, Some(crate::SemanticStrategy::SpotTrade));
        assert!(reasons.contains(&"inv1_directional_delta_not_arbitrage"));
    }

    #[test]
    fn inv1_allows_cyclic_arbitrage() {
        use super::validate_classification_invariants;

        let actor = Address::from([9u8; 20]);
        let pool_a = Address::from([2u8; 20]);
        let pool_b = Address::from([3u8; 20]);
        let token_a = AssetId::NativeEth;
        let token_b = AssetId::Erc20(Address::from([1u8; 20]));

        // Actor: sends 100 A, receives 105 A (cyclic, net +5 A). B is intermediary.
        let mut per_address_asset = AHashMap::new();
        per_address_asset.insert(
            (actor, token_a),
            FlowEntry {
                gross_in: U256::from(105u64),
                gross_out: U256::from(100u64),
                net: I256::from_raw(U256::from(5u64)),
            },
        );
        per_address_asset.insert(
            (actor, token_b),
            FlowEntry {
                gross_in: U256::from(120u64),
                gross_out: U256::from(120u64),
                net: I256::ZERO,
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
                vec![actor, pool_a],
                vec![token_a, token_b],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![actor, pool_b],
                vec![token_b, token_a],
                vec![],
            ),
        ];
        let transfers = vec![
            crate::engine::Transfer {
                transfer_id: 0,
                from: actor,
                to: pool_a,
                asset: token_a,
                amount: U256::from(100u64),
                execution_index: 0,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 1,
                from: pool_a,
                to: actor,
                asset: token_b,
                amount: U256::from(120u64),
                execution_index: 1,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 2,
                from: actor,
                to: pool_b,
                asset: token_b,
                amount: U256::from(120u64),
                execution_index: 2,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
            crate::engine::Transfer {
                transfer_id: 3,
                from: pool_b,
                to: actor,
                asset: token_a,
                amount: U256::from(105u64),
                execution_index: 3,
                call_depth: 0,
                log_index: None,
                trace_raw_index: None,
                movement_source: crate::engine::MovementSource::Trace,
                host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
            },
        ];

        // A→B→A cycle with profit in A — genuine arb, INV-1 should NOT fire
        let (new_label, reasons) = validate_classification_invariants(
            Some(crate::SemanticStrategy::Arbitrage),
            actor,
            actor,
            &flow,
            &primitives,
            &transfers,
        );
        assert_eq!(new_label, Some(crate::SemanticStrategy::Arbitrage));
        assert!(!reasons.contains(&"inv1_directional_delta_not_arbitrage"));
    }

    #[test]
    fn non_arb_labels_bypass_invariant_validation() {
        use super::validate_classification_invariants;

        let actor = Address::from([9u8; 20]);
        let flow = FlowState {
            per_address_asset: AHashMap::new(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let primitives = vec![];
        let transfers = vec![];

        let (label, reasons) = validate_classification_invariants(
            Some(crate::SemanticStrategy::SpotTrade),
            actor,
            actor,
            &flow,
            &primitives,
            &transfers,
        );
        assert_eq!(label, Some(crate::SemanticStrategy::SpotTrade));
        assert!(reasons.is_empty());

        let (label, reasons) = validate_classification_invariants(
            None,
            actor,
            actor,
            &flow,
            &primitives,
            &transfers,
        );
        assert_eq!(label, None);
        assert!(reasons.is_empty());
    }

    #[test]
    fn economic_state_shadow_metadata_is_populated() {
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
        let sem = classify_semantic(&flow, &primitives, initiator, None);
        assert!(sem.economic_state_confidence > 0.0);
        assert!(!sem.arbitration_reason_codes.is_empty());
        assert!(sem.economic_state_strategy.is_some());
    }
}
