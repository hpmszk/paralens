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
//! quality.

pub mod derived;
pub mod execution_pricing;
pub mod execution_quality;
pub mod price;
pub mod types;

pub mod balance_simulation;
mod flash_fees;
pub mod gas;
mod invariants;
mod lp_valuation;
mod strategy_rules;

pub use balance_simulation::{simulate_peak_capital_at_risk, CapitalAtRisk};
pub use derived::{compute_derived, ComplexityTier, DerivedMetrics, ProfitAsset};
pub use execution_quality::{
    compute_execution_quality, compute_execution_quality_async, ExecutionQuality,
};
pub use gas::u256_to_f64_18dec;
pub use invariants::{check_invariants, InvariantViolation};
pub use price::{LayeredPriceResolver, PoolDepthProvider, PriceError, PriceProvider, PriceQuote};
pub use types::{
    AssetPnL, ConfidenceTier, PriceSource, StrategyPnLResult, TransactionPnL, ValuationConfidence,
    ValuationMethod,
};

use alloy_primitives::{I256, U256};

use crate::engine::{AssetId, FlowState, GasAccounting, Primitive, PrimitiveKind, Transfer};
use crate::semantic::{
    build_economic_context, narrative_fallback_hint_for_ctx, CounterpartyRole, FundingStrategy,
    SemanticClassification, SemanticStrategy,
};
use crate::economic_state::build_economic_state;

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
    flow: &FlowState,
    transfers: &[Transfer],
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    gas_accounting: &GasAccounting,
    price_provider: &dyn PriceProvider,
) -> TransactionPnL {
    let initiator = semantic.initiator;
    let effective_initiator = semantic.effective_initiator;
    let user_boundary_actor = semantic.user_boundary_address;
    // Narrative core strategy fallback:
    // when the classifier is low-confidence, `semantic.semantic_strategy` can be `None`.
    // For PnL we still want a concrete rule-set for cycle/arbitrage txs.
    let strategy: Option<SemanticStrategy> = match semantic.semantic_strategy {
        Some(s) => Some(s),
        None => {
            let ctx = build_economic_context(flow, primitives, initiator, semantic.block_miner);
            let hint = narrative_fallback_hint_for_ctx(
                &semantic.economic_narrative.route,
                &ctx,
                primitives,
            );
            match hint {
                Some(SemanticStrategy::Arbitrage) => {
                    match semantic.economic_narrative.strategy.funding_strategy {
                        FundingStrategy::FlashLoan { .. } => {
                            Some(SemanticStrategy::FlashLoanArbitrage)
                        }
                        _ => Some(SemanticStrategy::Arbitrage),
                    }
                }
                Some(SemanticStrategy::Liquidation) => {
                    match semantic.economic_narrative.strategy.funding_strategy {
                        FundingStrategy::FlashLoan { .. } => {
                            Some(SemanticStrategy::FlashLoanLiquidation)
                        }
                        _ => Some(SemanticStrategy::Liquidation),
                    }
                }
                other => other,
            }
        }
    };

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

    let proposer_payment_usd = match semantic.block_miner.filter(|m| !m.is_zero()) {
        Some(miner) => {
            let wei: U256 = transfers
                .iter()
                .filter(|t| {
                    matches!(t.asset, AssetId::NativeEth) && t.to == miner && t.from != miner
                })
                .fold(U256::ZERO, |acc, t| acc.saturating_add(t.amount));
            if wei.is_zero() || eth_price_usd <= 0.0 {
                0.0
            } else {
                gas::u256_to_f64_18dec(wei) * eth_price_usd
            }
        }
        None => 0.0,
    };

    let route = &semantic.economic_narrative.route;
    let is_same_asset_start_end = route
        .first()
        .zip(route.last())
        .map(|(first, last)| first.input_asset == last.output_asset)
        .unwrap_or(false);
    let is_closed_cycle = semantic.execution_graph.has_cycle && is_same_asset_start_end;

    // Decide which address we attribute the PnL to.
    // Primary source is the semantic actor boundary inferred at L6. This avoids
    // re-deriving actor identity with L7-local heuristics.
    let state_actor = build_economic_state(
        flow,
        primitives,
        initiator,
        user_boundary_actor,
        semantic.user_boundary_confidence,
    )
    .actor
    .primary;
    let state_confident = semantic.economic_state_confidence >= 0.7;
    let pnl_actor = if state_confident && !state_actor.is_zero() {
        state_actor
    } else if user_boundary_actor.is_zero() {
        if is_closed_cycle {
            semantic
                .economic_summary
                .counterparty_roles
                .iter()
                .find(|(_, role)| *role == CounterpartyRole::Recipient)
                .map(|(addr, _)| *addr)
                .unwrap_or(effective_initiator)
        } else {
            effective_initiator
        }
    } else {
        user_boundary_actor
    };
    if pnl_actor != semantic.user_boundary_address
        && semantic.economic_state_confidence >= 0.7
    {
        log::warn!(
            "L7 attribution mismatch: semantic user_boundary={:?} pnl_actor={:?}",
            semantic.user_boundary_address,
            pnl_actor
        );
    }

    // ---------------------------------------------------------------
    // 3. Price each asset in pnl_actor net deltas (from flow).
    // ---------------------------------------------------------------
    let mut per_asset_net: Vec<AssetPnL> = Vec::new();

    let actor_net_delta: std::collections::HashMap<AssetId, I256> = flow
        .per_address_asset
        .iter()
        .filter(|((addr, _asset), _e)| *addr == pnl_actor)
        .filter_map(|((_, asset), e)| {
            if e.net == I256::ZERO {
                None
            } else {
                Some((*asset, e.net))
            }
        })
        .collect();

    for (asset, &net_amount) in &actor_net_delta {
        // Skip LP burn tokens for LiquidityRemoval.
        if lp_valuation::is_lp_burn(strategy, asset, &actor_net_delta, primitives) {
            continue;
        }

        let (price_used, usd_value, method, source, confidence, decimals) =
            match price_provider.price_at_block(asset, block_number).await {
                Ok(q) => {
                    // Hard sanity: discard obviously insane spot prices; treat as unpriced.
                    if q.price_usd > 1_000_000.0 {
                        (
                            0.0,
                            0.0,
                            ValuationMethod::Unpriced,
                            PriceSource::None,
                            0.0,
                            q.decimals,
                        )
                    } else {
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
            asset: *asset,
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
        pnl_actor,
        &actor_net_delta,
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
    // 6.5 Execution-space edge PnL + cycle capital basis.
    // ---------------------------------------------------------------
    let (raw_execution_pnl_usd, execution_capital_deployed_usd) =
        compute_execution_edge_pnl(pnl_actor, primitives, transfers, block_number, price_provider)
            .await;

    // ---------------------------------------------------------------
    // 6. Net balance change in USD.
    // ---------------------------------------------------------------
    let net_balance_change_usd: f64 = per_asset_net.iter().map(|a| a.usd_value).sum();

    // Trusted vs untrusted flow decomposition for downstream consumers.
    let mut trusted_flow_usd = 0.0;
    let mut untrusted_flow_usd = 0.0;
    for a in &per_asset_net {
        if a.confidence < 0.8 || a.usd_value.abs() > 1_000_000_000_000.0 {
            untrusted_flow_usd += a.usd_value;
        } else {
            trusted_flow_usd += a.usd_value;
        }
    }

    // ---------------------------------------------------------------
    // 6.7 Cross-reference sanity: execution PnL must not diverge wildly
    //     from the balance-space net change. When the two disagree by
    //     more than 100× the higher-confidence balance figure, clamp the
    //     execution figure to the balance figure.  This catches shitcoin
    //     valuation explosions (huge token integers × fragile DEX price).
    // ---------------------------------------------------------------
    let execution_pnl_usd = sanitize_execution_pnl(
        raw_execution_pnl_usd,
        net_balance_change_usd,
        execution_capital_deployed_usd,
        gas_cost_usd,
    );

    // ---------------------------------------------------------------
    // 7. Strategy-specific PnL rules.
    // ---------------------------------------------------------------
    let strategy_result = strategy_rules::apply_strategy_rules(
        strategy,
        &semantic.economic_meta,
        &per_asset_net,
        net_balance_change_usd,
        execution_pnl_usd,
        is_closed_cycle,
        gas_cost_usd,
        flash_loan_fees_usd,
    );

    // ---------------------------------------------------------------
    // 8. Aggregate valuation confidence.
    // ---------------------------------------------------------------
    let valuation_confidence = aggregate_confidence(&per_asset_net);

    // ---------------------------------------------------------------
    // 8.5 Build valuation warnings.
    // ---------------------------------------------------------------
    let valuation_warnings = build_valuation_warnings(
        raw_execution_pnl_usd,
        execution_pnl_usd,
        &per_asset_net,
        flow,
    );

    // ---------------------------------------------------------------
    // 9. Assemble TransactionPnL.
    // ---------------------------------------------------------------
    let pnl = TransactionPnL {
        block_number,
        block_timestamp,
        net_balance_change_usd,
        strategy_net_after_costs_usd: strategy_result.strategy_net_after_costs_usd,
        atomic_profit_usd: strategy_result.atomic_profit_usd,
        execution_pnl_usd,
        unrealized_pnl_usd: strategy_result.unrealized_pnl_usd,
        execution_capital_deployed_usd,
        is_closed_cycle,
        gas_cost_usd,
        flash_loan_fees_usd,
        proposer_payment_usd,
        per_asset_net,
        contains_open_exposure: strategy_result.contains_open_exposure,
        contains_new_debt: strategy_result.contains_new_debt,
        valuation_confidence,
        valuation_warnings,
        net_flow_usd: net_balance_change_usd,
        trusted_flow_usd,
        untrusted_flow_usd,
    };

    // ---------------------------------------------------------------
    // 10. Invariant checks (log warnings, never panic).
    // ---------------------------------------------------------------
    let violations = check_invariants(&pnl, strategy, is_closed_cycle);
    for v in &violations {
        log::warn!("L7 invariant violation [{}]: {}", v.rule, v.details);
    }

    pnl
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build structured valuation warnings surfaced to the API consumer.
fn build_valuation_warnings(
    raw_execution_pnl_usd: f64,
    clamped_execution_pnl_usd: f64,
    per_asset_net: &[AssetPnL],
    flow: &FlowState,
) -> Vec<String> {
    let mut warnings = Vec::new();

    if (raw_execution_pnl_usd - clamped_execution_pnl_usd).abs() > 1e-6 {
        warnings.push(format!(
            "execution_pnl_capped: raw {:.2} clamped to {:.2}",
            raw_execution_pnl_usd, clamped_execution_pnl_usd
        ));
    }

    let has_low_confidence = per_asset_net
        .iter()
        .any(|a| a.confidence > 0.0 && a.confidence < 0.5);
    if has_low_confidence {
        warnings.push("low_liquidity_token: at least one asset priced with sub-0.5 confidence".into());
    }

    if !flow.conservation_warnings.is_empty() {
        warnings.push("fee_on_transfer_suspected: flow conservation violated".into());
    }

    warnings
}

/// Clamp execution PnL when it diverges from the balance-space figure by an
/// unreasonable factor.  The balance-space figure uses per-asset confidence and
/// is less susceptible to single-token pricing explosions because it aggregates
/// across the whole actor position.
///
/// Rules:
///   1. Build `account_like_ref` = max(|nbc|, 10× gas, 5%× execution capital, ε).
///   2. If |execution_pnl| ≤ 100× `account_like_ref`, keep it.
///   3. Otherwise clamp to `net_balance_change_usd`.
///
/// `execution_capital_deployed` is max edge *input* notional; using it verbatim as
/// the scale would bless ~10×-global-cap noise as "reasonable" on flat round-trips.
fn sanitize_execution_pnl(
    raw: f64,
    net_balance_change_usd: f64,
    capital_deployed_usd: f64,
    gas_cost_usd: f64,
) -> f64 {
    const DIVERGENCE_FACTOR: f64 = 100.0;
    /// Floor scale from leg notional so near-zero `nbc` on profitable arbs is not
    /// immediately crushed, while round-trips with huge single-leg notionals still
    /// tie to a small balance move (this tx: ~$499 leg vs ~$0.68 nbc).
    const CAPITAL_FRACTION_FOR_SCALE: f64 = 0.05;

    let nbc_abs = net_balance_change_usd.abs();
    // Prefer accounting + gas over raw `capital_deployed` as the primary trust
    // anchor: the latter is max edge *input* and can be full swap notional on an
    // economically flat round-trip, which would let bogus execution PnL pass (10×
    // global edge cap × 100× here ≈ 1000× leg noise).
    let account_like_ref = nbc_abs
        .max(gas_cost_usd * 10.0)
        .max(capital_deployed_usd * CAPITAL_FRACTION_FOR_SCALE)
        .max(1e-9);

    if account_like_ref < 1e-9 {
        return raw.clamp(-1.0, 1.0);
    }

    let cap = account_like_ref * DIVERGENCE_FACTOR;
    if raw.abs() <= cap {
        return raw;
    }

    log::warn!(
        "L7: execution_pnl_usd sanity clamp: raw={:.2} capped to nbc={:.2} \
         (account_like_ref={:.2})",
        raw,
        net_balance_change_usd,
        account_like_ref,
    );
    net_balance_change_usd
}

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

/// Per-edge cap: an edge's net PnL contribution cannot exceed this multiple
/// of the edge's input USD value.  Prevents low-confidence token pricing from
/// blowing up execution PnL (e.g. meme/tax tokens with fragile DEX TWAP).
const EDGE_PNL_TO_INPUT_CAP: f64 = 5.0;

/// Global cap: total execution PnL cannot exceed this multiple of the sum of
/// all edge inputs.  A second safety net for multi-leg explosions.
const GLOBAL_EXECUTION_PNL_TO_CAPITAL_CAP: f64 = 10.0;

async fn compute_execution_edge_pnl(
    initiator: alloy_primitives::Address,
    primitives: &[Primitive],
    transfers: &[Transfer],
    block_number: u64,
    price_provider: &dyn PriceProvider,
) -> (f64, f64) {
    use std::collections::HashMap;
    let mut price_cache: HashMap<AssetId, Option<(f64, u8, f64)>> = HashMap::new();
    let mut total_execution_pnl_usd: f64 = 0.0;
    let mut max_edge_input_usd: f64 = 0.0;
    let mut total_edge_input_usd: f64 = 0.0;

    for primitive in primitives {
        if primitive.kind != PrimitiveKind::Exchange {
            continue;
        }

        let mut per_asset_net: HashMap<AssetId, I256> = HashMap::new();
        for transfer_ref in &primitive.transfer_refs {
            let Some(transfer) = transfers.get(transfer_ref.0) else {
                continue;
            };
            if transfer.from == initiator {
                *per_asset_net.entry(transfer.asset).or_insert(I256::ZERO) -=
                    I256::from_raw(transfer.amount);
            }
            if transfer.to == initiator {
                *per_asset_net.entry(transfer.asset).or_insert(I256::ZERO) +=
                    I256::from_raw(transfer.amount);
            }
        }
        if per_asset_net.is_empty() {
            continue;
        }
        let mut edge_value_in_usd = 0.0;
        let mut edge_value_out_usd = 0.0;
        let mut has_low_confidence_asset = false;
        for (asset, net_amount) in per_asset_net {
            let cached = if let Some(c) = price_cache.get(&asset) {
                *c
            } else {
                let fetched = match price_provider.price_at_block(&asset, block_number).await {
                    Ok(q) => Some((q.price_usd, q.decimals, q.confidence)),
                    Err(_) => None,
                };
                price_cache.insert(asset, fetched);
                fetched
            };

            let Some((price_usd, decimals, confidence)) = cached else {
                continue;
            };
            if confidence < 0.5 {
                has_low_confidence_asset = true;
            }
            let usd = i256_to_f64_decimals(net_amount, decimals) * price_usd;
            if usd > 0.0 {
                edge_value_out_usd += usd;
            } else if usd < 0.0 {
                edge_value_in_usd += usd.abs();
            }
        }

        // L4 may group transfers into `Exchange` that are not a single swap for this
        // actor (e.g. WETH in on ref 0 and unrelated JESUS leg on ref 5). One-sided
        // USD legs make `edge_pnl` look like pure "profit" equal to full notional.
        if edge_value_in_usd < 1e-12 || edge_value_out_usd < 1e-12 {
            continue;
        }

        let edge_pnl = edge_value_out_usd - edge_value_in_usd;

        let capped_edge_pnl = if has_low_confidence_asset && edge_value_in_usd > 1e-12 {
            let cap = edge_value_in_usd * EDGE_PNL_TO_INPUT_CAP;
            edge_pnl.clamp(-cap, cap)
        } else {
            edge_pnl
        };

        max_edge_input_usd = max_edge_input_usd.max(edge_value_in_usd);
        total_edge_input_usd += edge_value_in_usd;
        total_execution_pnl_usd += capped_edge_pnl;
    }

    if total_edge_input_usd > 1e-12 {
        let global_cap = total_edge_input_usd * GLOBAL_EXECUTION_PNL_TO_CAPITAL_CAP;
        total_execution_pnl_usd = total_execution_pnl_usd.clamp(-global_cap, global_cap);
    }

    (total_execution_pnl_usd, max_edge_input_usd)
}

#[cfg(test)]
mod valuation_sanity_tests {
    use super::sanitize_execution_pnl;

    #[test]
    fn sanitize_clamps_insane_execution_pnl_to_nbc() {
        let nbc = 0.68;
        let capital = 499.0;
        let gas = 0.64;
        let raw = 3_800_000_000.0;
        let out = sanitize_execution_pnl(raw, nbc, capital, gas);
        assert!((out - nbc).abs() < 1e-6, "expected clamp to nbc, got {out}");
    }

    #[test]
    fn sanitize_keeps_reasonable_execution_pnl() {
        let nbc = 10.0;
        let capital = 1000.0;
        let gas = 1.0;
        let raw = 25.0;
        let out = sanitize_execution_pnl(raw, nbc, capital, gas);
        assert!((out - raw).abs() < 1e-9);
    }
}
