//! Layer 8 — Derived metrics (Trader Analyst).
//!
//! Computes a single DTO from L7 PnL + L6 semantic + gas + outcome for API/UI.
//! No new data sources; no false positives (only flags we can support).

use crate::engine::{AssetId, ExecutionOutcome, GasAccounting};
use crate::pnl::types::{ConfidenceTier, TransactionPnL};
use crate::{
    CompositeComplexity, FundingStrategy, SemanticClassification, SemanticStrategy, StrategyResult,
};
use std::fmt;

/// Complexity tier for derived metrics (spec: Simple | Moderate | High).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComplexityTier {
    Simple,
    Moderate,
    High,
}

impl fmt::Display for ComplexityTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ComplexityTier::Simple => write!(f, "Simple"),
            ComplexityTier::Moderate => write!(f, "Moderate"),
            ComplexityTier::High => write!(f, "High"),
        }
    }
}

/// Profit attributed to a single asset (spec ProfitAsset).
#[derive(Clone, Debug, PartialEq)]
pub struct ProfitAsset {
    pub asset: AssetId,
    pub amount_usd: f64,
}

/// L8 Derived metrics (Trader Analyst) — full DTO per FULL_API_SPEC.
///
/// This struct is the primary **Outcome (result) axis** in the `(strategy, funding, outcome)`
/// model, built purely from:
///
/// - L7 valuation and `TransactionPnL` (per-asset and total PnL, gas, flash fees).
/// - L6 semantic classification (`SemanticClassification` and its economic narrative).
/// - Execution outcome (`ExecutionOutcome`).
///
/// Strategy/intent and funding are owned by `semantic` modules; `DerivedMetrics` stays
/// registry-free and only summarizes what *actually happened economically* for API / UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExecutionResult {
    Profit,
    Loss,
    Neutral,
    GasLoss,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DerivedMetrics {
    pub net_pnl_after_gas_usd: f64,
    pub profitable_after_gas: bool,
    pub gas_efficiency_ratio: f64,
    pub total_cost_usd: f64,
    pub net_after_all_costs_usd: f64,
    pub capital_deployed_usd: f64,
    /// ROI = net_after_all_costs / capital_deployed. Set to 0.0 for flash loans (capital nets out).
    pub roi_decimal: f64,
    /// For flash loans: net_after_all_costs / flash_loan_fees when fees > 0. None otherwise.
    pub return_on_fees: Option<f64>,
    pub risk_flags: Vec<String>,
    pub atomic_closure: bool,
    pub funding_type: String,
    pub short_description: String,
    pub complexity_tier: ComplexityTier,
    pub hop_count: u32,
    pub composite: bool,
    pub hybrid: bool,
    pub ambiguous: bool,
    pub route_path: String,
    pub profit_by_asset_usd: Vec<ProfitAsset>,
    pub execution_summary: String,
    pub execution_result: ExecutionResult,
    pub is_arbitrage_like: bool,
    pub is_flashloan_backed: bool,
    pub is_failed_attempt: bool,
}

/// Format AssetId for human-readable route/short description (no symbol registry).
fn format_asset_short(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => {
            let hex = hex::encode(addr.as_slice());
            if hex.len() >= 10 {
                format!("0x{}…{}", &hex[..6], &hex[hex.len() - 4..])
            } else {
                format!("0x{hex}")
            }
        }
        AssetId::Nft(addr, id) => {
            let hex = hex::encode(addr.as_slice());
            let short = if hex.len() >= 10 {
                format!("0x{}…{}", &hex[..6], &hex[hex.len() - 4..])
            } else {
                format!("0x{hex}")
            };
            format!("NFT:{short}#{id}")
        }
        AssetId::Erc1155(addr, id) => {
            let hex = hex::encode(addr.as_slice());
            let short = if hex.len() >= 10 {
                format!("0x{}…{}", &hex[..6], &hex[hex.len() - 4..])
            } else {
                format!("0x{hex}")
            };
            format!("ERC1155:{short}#{id}")
        }
    }
}

/// Threshold: gas cost / capital_deployed above this ratio flags "High gas relative to capital".
const GAS_VS_CAPITAL_RATIO_THRESHOLD: f64 = 0.5;
const MIN_CAPITAL_USD: f64 = 0.01;

/// Build risk_flags from data we have only (no "High Slippage" or "MEV Contest").
fn build_risk_flags(
    outcome: &ExecutionOutcome,
    pnl: &TransactionPnL,
    ambiguous: bool,
) -> Vec<String> {
    let mut flags = Vec::new();
    if !outcome.is_success() {
        flags.push("Reverted".to_string());
    }
    if matches!(
        pnl.valuation_confidence.tier,
        ConfidenceTier::Low | ConfidenceTier::None
    ) {
        flags.push("Low valuation confidence".to_string());
    }
    if pnl.contains_open_exposure {
        flags.push("Open exposure".to_string());
    }
    if pnl.contains_new_debt {
        flags.push("New debt".to_string());
    }
    if ambiguous {
        flags.push("Ambiguous strategy".to_string());
    }
    let capital_deployed_usd = if pnl.is_closed_cycle && pnl.execution_capital_deployed_usd > 0.0 {
        pnl.execution_capital_deployed_usd
    } else {
        pnl.per_asset_net
            .iter()
            .map(|a| (-a.usd_value).max(0.0))
            .sum()
    };
    if capital_deployed_usd > 1e-12
        && pnl.gas_cost_usd / capital_deployed_usd > GAS_VS_CAPITAL_RATIO_THRESHOLD
    {
        flags.push("High gas relative to capital".to_string());
    }

    for w in &pnl.valuation_warnings {
        if w.starts_with("execution_pnl_capped") {
            flags.push("Valuation capped: execution PnL was sanity-limited due to unreliable token pricing".to_string());
        } else if w.starts_with("fee_on_transfer_suspected") {
            flags.push("Fee-on-transfer token suspected: token transfer taxes may distort valuation".to_string());
        } else if w.starts_with("low_liquidity_token") {
            flags.push("Low liquidity token: at least one asset priced via low-confidence DEX source".to_string());
        }
    }

    if capital_deployed_usd < MIN_CAPITAL_USD {
        flags.push("ROI undefined: zero or undefined capital basis".to_string());
        if pnl.net_flow_usd.abs() > 1e-6 {
            flags.push("Capital estimate: zero capital but non-zero net USD flow; treat ROI and sizing as low-confidence".to_string());
        }
    }
    if pnl.valuation_confidence.score < 0.5 {
        flags.push("ROI low confidence: insufficient valuation confidence".to_string());
    }

    flags
}

/// Map funding strategy to string for funding_type.
fn funding_type_string(funding: &FundingStrategy) -> String {
    match funding {
        FundingStrategy::None => "None".to_string(),
        FundingStrategy::PreFunded => "PreFunded".to_string(),
        FundingStrategy::FlashLoan { .. } => "FlashLoan".to_string(),
        FundingStrategy::Mixed => "Mixed".to_string(),
    }
}

/// Complexity tier: Simple when small and not composite/hybrid; High when composite or large.
fn complexity_tier(
    sr: &StrategyResult,
    route_len: usize,
    largest_component_size: usize,
) -> ComplexityTier {
    let composite = sr.composite;
    let hybrid = sr.hybrid;
    let comp_complexity = sr.composite_complexity;

    if composite || comp_complexity == CompositeComplexity::High || largest_component_size > 15 {
        ComplexityTier::High
    } else if !composite && !hybrid && largest_component_size <= 5 && route_len <= 2 {
        ComplexityTier::Simple
    } else {
        ComplexityTier::Moderate
    }
}

/// Build route_path from economic_narrative.route (first input_asset then each output_asset).
fn build_route_path(route: &[crate::RouteStep]) -> String {
    if route.is_empty() {
        return String::new();
    }
    let mut parts = Vec::with_capacity(route.len() + 1);
    parts.push(format_asset_short(&route[0].input_asset));
    for step in route {
        parts.push(format_asset_short(&step.output_asset));
    }
    parts.join(" → ")
}

/// Build short_description: "{Strategy}: {route}. {Profit line}."
fn build_short_description(
    semantic: &SemanticClassification,
    route_path: &str,
    pnl: &TransactionPnL,
) -> String {
    let strategy_str = semantic
        .semantic_strategy
        .as_ref()
        .map(|s| format!("{s}"))
        .unwrap_or_else(|| "Unknown".to_string());

    let profit_line = if let Some(a) = pnl.atomic_profit_usd {
        if a > 0.0 {
            format!("Atomic profit +${:.2}", a)
        } else if a < 0.0 {
            format!("Atomic profit ${:.2}", a)
        } else {
            "Atomic profit $0.00".to_string()
        }
    } else {
        let nbc = pnl.net_balance_change_usd;
        if nbc > 0.0 {
            format!("Net wallet +${:.2}", nbc)
        } else if nbc < 0.0 {
            format!("Net wallet ${:.2}", nbc)
        } else {
            "Net wallet $0.00".to_string()
        }
    };

    if route_path.is_empty() {
        format!("{strategy_str}. {profit_line}.")
    } else {
        format!("{strategy_str}: {route_path}. {profit_line}.")
    }
}

/// Build execution_summary from ExecutionGraphMetadata.
fn build_execution_summary(
    component_count: usize,
    largest_component_size: usize,
    has_cycle: bool,
) -> String {
    let cycle_str = if has_cycle { "cycle" } else { "no cycle" };
    format!(
        "{} component(s), {} transfer(s), {}",
        component_count, largest_component_size, cycle_str
    )
}

/// Compute L8 derived metrics from PnL, semantic, gas, and outcome.
///
/// All fields are derived from existing data; no divisions by zero (use 0.0 when denominator is 0).
pub fn compute_derived(
    pnl: &TransactionPnL,
    semantic: &SemanticClassification,
    _gas: &GasAccounting,
    outcome: &ExecutionOutcome,
) -> DerivedMetrics {
    let sr = &semantic.strategy_result;
    let narrative = &semantic.economic_narrative;
    let route = &narrative.route;
    let eg = &semantic.execution_graph;

    // Sanity: structural round-trip topology should generally align with a closed-cycle PnL view.
    if matches!(
        semantic.structural_profile.topology,
        crate::TopologyKind::RoundTrip
    ) && !pnl.is_closed_cycle
    {
        log::warn!(
            "L8: topology=RoundTrip but pnl.is_closed_cycle=false; \
             check execution graph vs PnL alignment for tx at block {}",
            pnl.block_number
        );
    }

    // `strategy_net_after_costs_usd` is already net of gas and (when applicable) flash-loan fees.
    let net_pnl_after_gas_usd = pnl.strategy_net_after_costs_usd;
    let profitable_after_gas = pnl
        .atomic_profit_usd
        .is_some_and(|a| a > 0.0);

    let total_cost_usd = pnl.gas_cost_usd + pnl.flash_loan_fees_usd;
    let net_after_all_costs_usd = pnl.strategy_net_after_costs_usd;

    let gross_profit = pnl.atomic_profit_usd.unwrap_or(0.0).max(0.0);
    let gas_efficiency_ratio = if pnl.gas_cost_usd > 0.0 {
        gross_profit / pnl.gas_cost_usd
    } else {
        0.0
    };

    let is_arbitrage_like =
        matches!(
            semantic.semantic_strategy,
            Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage)
        ) || !narrative.profit.is_empty()
            || (eg.has_cycle && sr.ambiguous);

    // Any closed-cycle route (round trips, aggregators, arbitrage) can have near-zero
    // net balance change while still using substantial intra-tx capital. For such cases
    // prefer execution-space capital over balance-space estimates.
    let uses_execution_capital = pnl.is_closed_cycle;

    let balance_capital_deployed_usd: f64 = pnl
        .per_asset_net
        .iter()
        .map(|a| (-a.usd_value).max(0.0))
        .sum();
    let mut capital_deployed_usd =
        if uses_execution_capital && pnl.execution_capital_deployed_usd > 0.0 {
            pnl.execution_capital_deployed_usd
        } else {
            balance_capital_deployed_usd
        };

    // Clamp obviously insane capital figures when valuation confidence is low or none.
    if capital_deployed_usd > 1_000_000_000.0
        && matches!(
            pnl.valuation_confidence.tier,
            ConfidenceTier::Low | ConfidenceTier::None
        )
    {
        capital_deployed_usd = 0.0;
    }
    if capital_deployed_usd > 0.0 {
        capital_deployed_usd = capital_deployed_usd.max(MIN_CAPITAL_USD);
    }

    let is_flashloan_backed = matches!(
        narrative.strategy.funding_strategy,
        crate::FundingStrategy::FlashLoan { .. }
    );

    // For flash loans, capital is atomically borrowed and never owned — capital_deployed
    // from net deltas is near-zero (flash amount nets out). ROI is mathematically undefined.
    let roi_decimal = if is_flashloan_backed {
        0.0
    } else if capital_deployed_usd >= MIN_CAPITAL_USD
        && pnl.valuation_confidence.score >= 0.5
    {
        net_after_all_costs_usd / capital_deployed_usd
    } else {
        0.0
    };

    let return_on_fees = if is_flashloan_backed && pnl.flash_loan_fees_usd > 1e-12 {
        Some(net_after_all_costs_usd / pnl.flash_loan_fees_usd)
    } else {
        None
    };

    // Reconstruct pre-fee/gas strategy base from L7 strategy net.
    let gross_alpha_before_costs_usd = pnl.strategy_net_after_costs_usd
        + pnl.gas_cost_usd
        + pnl.flash_loan_fees_usd;

    let execution_result = if !outcome.is_success() {
        ExecutionResult::Loss
    } else if gross_alpha_before_costs_usd > 1e-9 {
        ExecutionResult::Profit
    } else if gross_alpha_before_costs_usd < -1e-9 {
        ExecutionResult::Loss
    } else if pnl.strategy_net_after_costs_usd < -1e-9 {
        ExecutionResult::GasLoss
    } else {
        ExecutionResult::Neutral
    };

    let risk_flags = build_risk_flags(outcome, pnl, sr.ambiguous);

    let atomic_closure = narrative.strategy.capital_model.atomic_closure;
    let funding_type = funding_type_string(&narrative.strategy.funding_strategy);

    let route_path = build_route_path(route);
    let short_description = build_short_description(semantic, &route_path, pnl);

    let hop_count = route.len() as u32;
    let complexity_tier = complexity_tier(sr, route.len(), eg.largest_component_size);

    let mut profit_by_asset_usd: Vec<ProfitAsset> = pnl
        .per_asset_net
        .iter()
        .filter(|a| a.usd_value > 0.0)
        .map(|a| ProfitAsset {
            asset: a.asset,
            amount_usd: a.usd_value,
        })
        .collect();
    profit_by_asset_usd.sort_by(|a, b| {
        b.amount_usd
            .partial_cmp(&a.amount_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let execution_summary =
        build_execution_summary(eg.component_count, eg.largest_component_size, eg.has_cycle);

    let is_liquidation_like =
        matches!(
            semantic.semantic_strategy,
            Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation)
        ) || narrative.liquidation_shaped;
    let is_failed_attempt = (is_arbitrage_like || is_liquidation_like)
        && matches!(
            execution_result,
            ExecutionResult::Loss | ExecutionResult::GasLoss
        );

    DerivedMetrics {
        net_pnl_after_gas_usd,
        profitable_after_gas,
        gas_efficiency_ratio,
        total_cost_usd,
        net_after_all_costs_usd,
        capital_deployed_usd,
        roi_decimal,
        return_on_fees,
        risk_flags,
        atomic_closure,
        funding_type,
        short_description,
        complexity_tier,
        hop_count,
        composite: sr.composite,
        hybrid: sr.hybrid,
        ambiguous: sr.ambiguous,
        route_path,
        profit_by_asset_usd,
        execution_summary,
        execution_result,
        is_arbitrage_like,
        is_flashloan_backed,
        is_failed_attempt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ExecutionGraphMetadata, GasAccounting, PrimitiveKind};
    use crate::pnl::types::{AssetPnL, TransactionPnL, ValuationConfidence};
    use crate::{
        CapitalModel, ClassificationConfidence, EconomicMeta, EconomicNarrative,
        LiquidityInteraction, MarketInteraction, NarrativeSupplyEffect, OutcomeKind, ProfitSummary,
        RouteStep, SemanticStrategy, StrategyClassification, StrategyDimensions, StructuralRegime,
        SupplyEffect, TopologyKind,
    };
    use alloy_primitives::{Address, I256, U256};

    fn dummy_semantic(strategy: Option<SemanticStrategy>) -> SemanticClassification {
        let initiator = Address::ZERO;
        SemanticClassification {
            primitive: PrimitiveKind::Exchange,
            initiator,
            effective_initiator: initiator,
            user_boundary_address: initiator,
            user_boundary_confidence: 1.0,
            user_boundary_derivation: crate::semantic::UserBoundaryDerivationKind::SignerIsActor,
            semantic_strategy: strategy,
            structural_profile: StrategyClassification {
                topology: TopologyKind::MultiExchange,
                outcome: OutcomeKind::Neutral,
                supply: SupplyEffect::None,
                regime: StructuralRegime::ExchangeOnly,
            },
            execution_graph: ExecutionGraphMetadata {
                component_count: 1,
                largest_component_size: 1,
                has_cycle: true,
                relay_like_addresses: Vec::new(),
            },
            strategy_result: StrategyResult {
                label: None,
                primary: None,
                activated: Vec::new(),
                all_scores: Vec::new(),
                evidence_breakdown: Vec::new(),
                composite: false,
                composite_complexity: CompositeComplexity::None,
                hybrid: false,
                ambiguous: false,
                confidence: ClassificationConfidence::High,
                ambiguity_reasons: Vec::new(),
            },
            decision_confidence: ClassificationConfidence::High,
            decision_ambiguous: false,
            decision_ambiguity_reasons: Vec::new(),
            economic_meta: EconomicMeta {
                capital_source: crate::CapitalSourceKind::Own,
                debt_lifecycle: crate::DebtLifecycle::None,
                market_interaction: MarketInteraction::MultiVenue,
                liquidity_interaction: LiquidityInteraction::None,
            },
            counterparty_addresses: Vec::new(),
            economic_summary: crate::EconomicSummary {
                capital_cycle: false,
                cycle_assets: Vec::new(),
                value_conserved: true,
                asset_conversion_paths: Vec::new(),
                asset_transformation: None,
                primary_recipient: None,
                counterparty_roles: Vec::new(),
                initiator_net_delta: std::collections::HashMap::new(),
                supply_changes: std::collections::HashMap::new(),
            },
            economic_narrative: EconomicNarrative {
                strategy: StrategyDimensions {
                    funding_strategy: FundingStrategy::PreFunded,
                    capital_model: CapitalModel {
                        borrowed_capital: false,
                        external_capital_required: false,
                        atomic_closure: true,
                    },
                    supply_effect: NarrativeSupplyEffect::None,
                },
                route: vec![RouteStep {
                    input_asset: AssetId::NativeEth,
                    output_asset: AssetId::NativeEth,
                }],
                profit: vec![ProfitSummary {
                    asset: AssetId::NativeEth,
                    amount: I256::from_raw(U256::from(1u64)),
                }],
                liquidation_shaped: false,
            },
            block_miner: None,
            intent: crate::Intent::Extract,
            intent_confidence: 0.95,
            label_source: crate::LabelSource::Scorer,
            state_score_agreement: crate::LabelAgreement::Neither,
            economic_state_strategy: None,
            scorer_strategy: strategy,
            economic_state_confidence: 0.0,
            arbitration_reason_codes: vec![],
            tx_roles: crate::TransactionRoles::fallback(initiator),
        }
    }

    fn dummy_pnl(strategy_net: f64, gas: f64) -> TransactionPnL {
        TransactionPnL {
            block_number: 0,
            block_timestamp: 0,
            net_balance_change_usd: strategy_net,
            strategy_net_after_costs_usd: strategy_net,
            atomic_profit_usd: Some(strategy_net),
            execution_pnl_usd: strategy_net,
            unrealized_pnl_usd: 0.0,
            execution_capital_deployed_usd: 0.0,
            is_closed_cycle: true,
            gas_cost_usd: gas,
            flash_loan_fees_usd: 0.0,
            proposer_payment_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
            valuation_confidence: ValuationConfidence {
                score: 1.0,
                tier: ConfidenceTier::High,
            },
            per_asset_net: vec![AssetPnL {
                asset: AssetId::NativeEth,
                net_amount: I256::ZERO,
                decimals: 18,
                price_used: 1.0,
                usd_value: strategy_net,
                valuation_method: crate::pnl::types::ValuationMethod::DirectOracle,
                price_source: crate::pnl::types::PriceSource::ChainlinkFeed,
                confidence: 1.0,
            }],
            valuation_warnings: vec![],
            net_flow_usd: strategy_net,
            trusted_flow_usd: strategy_net,
            untrusted_flow_usd: 0.0,
        }
    }

    fn zero_gas() -> GasAccounting {
        GasAccounting {
            gas_used: U256::ZERO,
            base_fee: None,
            priority_fee_per_gas: U256::ZERO,
            proposer_reward: U256::ZERO,
            burned_base_fee: U256::ZERO,
        }
    }

    #[test]
    fn execution_result_profit_and_loss() {
        let semantic = dummy_semantic(Some(crate::SemanticStrategy::Arbitrage));
        let success = ExecutionOutcome::Success {
            gas_used: U256::ZERO,
        };
        let pnl_profit = dummy_pnl(10.0, 1.0);
        let d_profit = compute_derived(&pnl_profit, &semantic, &zero_gas(), &success);
        assert_eq!(d_profit.execution_result, ExecutionResult::Profit);

        let pnl_loss = dummy_pnl(-1.0, 0.0);
        let d_loss = compute_derived(&pnl_loss, &semantic, &zero_gas(), &success);
        assert_eq!(d_loss.execution_result, ExecutionResult::Loss);
    }

    #[test]
    fn execution_result_gas_loss_and_flags() {
        let semantic = dummy_semantic(Some(crate::SemanticStrategy::Arbitrage));
        let success = ExecutionOutcome::Success {
            gas_used: U256::ZERO,
        };
        // `strategy_net_after_costs_usd` is net-of-costs, so a pure gas burn
        // should show up as strategy_net ≈ -gas_cost_usd.
        let pnl = dummy_pnl(-5.0, 5.0);
        let d = compute_derived(&pnl, &semantic, &zero_gas(), &success);
        assert_eq!(d.execution_result, ExecutionResult::GasLoss);
        assert!(d.is_arbitrage_like);
        assert!(d.is_failed_attempt);
        assert!(!d.is_flashloan_backed);
    }
}
