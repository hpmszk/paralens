//! Layer 8 — Derived metrics (Trader Analyst).
//!
//! Computes a single DTO from L7 PnL + L6 semantic + gas + outcome for API/UI.
//! No new data sources; no false positives (only flags we can support).

use crate::engine::{AssetId, ExecutionOutcome, GasAccounting};
use crate::pnl::types::{ConfidenceTier, TransactionPnL};
use crate::FundingStrategy;
use crate::semantic::SemanticClassification;
use crate::{CompositeComplexity, StrategyResult};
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
#[derive(Clone, Debug, PartialEq)]
pub struct DerivedMetrics {
    pub net_pnl_after_gas_usd: f64,
    pub profitable_after_gas: bool,
    pub gas_efficiency_ratio: f64,
    pub total_cost_usd: f64,
    pub net_after_all_costs_usd: f64,
    pub capital_deployed_usd: f64,
    pub roi_decimal: f64,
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
fn complexity_tier(sr: &StrategyResult, route_len: usize, largest_component_size: usize) -> ComplexityTier {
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

    let profit_line = if pnl.realized_pnl_usd > 0.0 {
        format!("Net +${:.2}", pnl.realized_pnl_usd)
    } else if pnl.realized_pnl_usd < 0.0 {
        format!("Net ${:.2}", pnl.realized_pnl_usd)
    } else {
        "Net $0.00".to_string()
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

    let net_pnl_after_gas_usd = pnl.realized_pnl_usd - pnl.gas_cost_usd;
    let profitable_after_gas = net_pnl_after_gas_usd > 0.0;

    let total_cost_usd = pnl.gas_cost_usd + pnl.flash_loan_fees_usd;
    let net_after_all_costs_usd = pnl.realized_pnl_usd - total_cost_usd;

    let gross_profit = pnl.realized_pnl_usd.max(0.0);
    let gas_efficiency_ratio = if pnl.gas_cost_usd > 0.0 {
        gross_profit / pnl.gas_cost_usd
    } else {
        0.0
    };

    let capital_deployed_usd: f64 = pnl
        .per_asset_net
        .iter()
        .map(|a| (-a.usd_value).max(0.0))
        .sum();

    let roi_decimal = if capital_deployed_usd > 0.0 {
        net_after_all_costs_usd / capital_deployed_usd
    } else {
        0.0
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
    profit_by_asset_usd.sort_by(|a, b| b.amount_usd.partial_cmp(&a.amount_usd).unwrap_or(std::cmp::Ordering::Equal));

    let execution_summary = build_execution_summary(
        eg.component_count,
        eg.largest_component_size,
        eg.has_cycle,
    );

    DerivedMetrics {
        net_pnl_after_gas_usd,
        profitable_after_gas,
        gas_efficiency_ratio,
        total_cost_usd,
        net_after_all_costs_usd,
        capital_deployed_usd,
        roi_decimal,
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
    }
}
