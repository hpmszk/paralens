//! Target analytics API shape from `issues/5.md` §5 — projection from [`crate::TxAnalysis`],
//! registry enrichment, decision signals, and optional L7 execution quality.

use serde::Serialize;

use crate::decision::TxDecisionView;
use crate::engine::{AssetId, PrimitiveKind};
use crate::pnl::{ConfidenceTier, ExecutionQuality};
use crate::registry::ProtocolRegistry;
use crate::semantic::CounterpartyRole;
use crate::stratergy_topology::collapsed_exchange_count;
use crate::stratergy_topology::TransactionClass;
use crate::TxAnalysis;

use super::decision::{
    all_decision_signals, intent_label, strategy_label, topology_label, tx_hash_hex,
};

#[derive(Clone, Debug, Serialize)]
pub struct AnalyticsResponse {
    pub tx_hash: String,
    pub chain_id: u64,
    pub block_number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_timestamp: Option<u64>,
    pub status: super::decision::TxStatus,
    pub initiator: String,
    pub tx_class: super::decision::TxClassLabel,
    pub intent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    pub topology: String,
    pub confidence: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub funding: Option<String>,
    pub is_composite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub economics: Option<FullEconomics>,
    pub structural: StructuralDetail,
    pub counterparties: Vec<CounterpartyItem>,
    pub assets: Vec<AssetItem>,
    pub route: Vec<RouteItem>,
    pub signals: Vec<super::decision::SignalItem>,
    pub gas: GasDetail,
    /// L7 execution-quality metrics when RPC pricing path computed them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_quality: Option<ExecutionQualityBlock>,
}

/// Mirrors roadmap execution-quality fields (subset serializable to JSON).
#[derive(Clone, Debug, Serialize)]
pub struct ExecutionQualityBlock {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_improvement_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_slippage_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liquidity_utilization_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venue_concentration_hhi: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas_to_gross_alpha_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_alpha_retention_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capital_efficiency: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_capital_at_risk_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas_competitiveness_percentile: Option<f64>,
    pub reason_codes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FullEconomics {
    pub capital_deployed_usd: f64,
    pub realized_pnl_usd: f64,
    pub gas_usd: f64,
    pub flash_loan_fees_usd: f64,
    pub net_usd: f64,
    pub roi_bps: f64,
    pub is_closed_cycle: bool,
    pub valuation_confidence: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct StructuralDetail {
    pub regime: String,
    pub supply_effect: String,
    pub exchange_count: u32,
    pub has_round_trip: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CounterpartyItem {
    pub address: String,
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_category: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetItem {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    pub direction: String,
    pub net_usd: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RouteItem {
    pub input_asset: String,
    pub output_asset: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct GasDetail {
    pub gas_used: String,
    pub gas_price_gwei: f64,
    pub gas_cost_usd: f64,
}

fn addr_hex(a: &alloy_primitives::Address) -> String {
    format!("0x{}", hex::encode(a.as_slice()))
}

fn asset_symbol(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => format!("0x{}", hex::encode(addr.as_slice())),
        AssetId::Nft(addr, id) => format!("0x{}#{}", hex::encode(addr.as_slice()), id),
        AssetId::Erc1155(addr, id) => format!("0x{}#{}", hex::encode(addr.as_slice()), id),
    }
}

fn asset_addr(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "native".to_string(),
        AssetId::Erc20(addr) | AssetId::Nft(addr, _) | AssetId::Erc1155(addr, _) => {
            format!("0x{}", hex::encode(addr.as_slice()))
        }
    }
}

fn tier_label(t: ConfidenceTier) -> &'static str {
    match t {
        ConfidenceTier::High => "high",
        ConfidenceTier::Medium => "medium",
        ConfidenceTier::Low => "low",
        ConfidenceTier::None => "none",
    }
}

fn counterparty_role_label(r: CounterpartyRole) -> &'static str {
    match r {
        CounterpartyRole::Relay => "relay",
        CounterpartyRole::Recipient => "recipient",
        CounterpartyRole::Source => "source",
        CounterpartyRole::TokenContract => "token_contract",
        CounterpartyRole::Transformer => "transformer",
        CounterpartyRole::BlockProposer => "block_proposer",
    }
}

fn u256_to_gwei_f64(u: alloy_primitives::U256) -> f64 {
    let v: u128 = u.try_into().unwrap_or(0);
    (v as f64) / 1e9
}

fn exchange_count_effective(primitives: &[crate::engine::Primitive]) -> u32 {
    let raw = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    collapsed_exchange_count(primitives, raw) as u32
}

fn execution_quality_block(eq: Option<&ExecutionQuality>) -> Option<ExecutionQualityBlock> {
    eq.map(|q| ExecutionQualityBlock {
        price_improvement_bps: q.price_improvement_bps,
        realized_slippage_bps: q.realized_slippage_bps,
        liquidity_utilization_ratio: q.liquidity_utilization_ratio,
        venue_concentration_hhi: q.venue_concentration_hhi,
        gas_to_gross_alpha_ratio: q.gas_to_gross_alpha_ratio,
        net_alpha_retention_pct: q.net_alpha_retention_pct,
        capital_efficiency: q.capital_efficiency,
        peak_capital_at_risk_usd: q.peak_capital_at_risk_usd,
        gas_competitiveness_percentile: q.gas_competitiveness_percentile,
        reason_codes: q.reason_codes.clone(),
    })
}

fn funding_label(analysis: &TxAnalysis) -> Option<String> {
    match &analysis.tx_class {
        TransactionClass::SystemOperation(_) => None,
        TransactionClass::EconomicStrategy(_) => {
            let mut x = format!("{:?}", analysis.semantic.economic_meta.capital_source);
            x.make_ascii_lowercase();
            Some(x)
        }
    }
}

/// §5 analytics DTO: full signal list (non-context), assets, route, registry-backed counterparties,
/// optional execution-quality metrics.
pub fn serialize_analytics(
    analysis: &TxAnalysis,
    view: &TxDecisionView,
    registry: &dyn ProtocolRegistry,
    execution_quality: Option<&ExecutionQuality>,
) -> AnalyticsResponse {
    let s = &analysis.semantic;
    let (tx_class, economics_full) = match &analysis.tx_class {
        TransactionClass::SystemOperation(_) => (super::decision::TxClassLabel::SystemOperation, None),
        TransactionClass::EconomicStrategy(_) => {
            let fe = analysis.economics().map(|e| {
                let roi_bps = e.roi.map(|r| r * 10_000.0).unwrap_or(0.0);
                FullEconomics {
                    capital_deployed_usd: analysis.pnl.as_ref().map(|p| p.execution_capital_deployed_usd).unwrap_or(0.0),
                    realized_pnl_usd: e.realized_pnl_usd,
                    gas_usd: e.gas_cost_usd,
                    flash_loan_fees_usd: e.flash_fees_usd,
                    net_usd: e.net_usd,
                    roi_bps,
                    is_closed_cycle: analysis.pnl.as_ref().map(|p| p.is_closed_cycle).unwrap_or(false),
                    valuation_confidence: analysis.pnl.as_ref()
                        .map(|p| tier_label(p.valuation_confidence.tier).to_string())
                        .unwrap_or_else(|| "Unknown".to_string()),
                }
            });
            (super::decision::TxClassLabel::Economic, fe)
        }
    };

    let strategy = analysis
        .strategy()
        .map(|s| strategy_label(s.label).to_string());

    let structural = StructuralDetail {
        regime: format!("{:?}", s.structural_profile.regime).to_lowercase(),
        supply_effect: format!("{:?}", s.structural_profile.supply).to_lowercase(),
        exchange_count: exchange_count_effective(&analysis.primitives),
        has_round_trip: matches!(
            s.structural_profile.topology,
            crate::TopologyKind::RoundTrip
        ),
    };

    let counterparties: Vec<CounterpartyItem> = s
        .counterparty_addresses
        .iter()
        .map(|addr| {
            let info = registry.lookup_protocol(addr);
            CounterpartyItem {
                address: addr_hex(addr),
                role: s
                    .economic_summary
                    .counterparty_roles
                    .iter()
                    .find(|(a, _)| a == addr)
                    .map(|(_, r)| counterparty_role_label(*r).to_string())
                    .unwrap_or_else(|| "unknown".to_string()),
                protocol_name: info.as_ref().map(|x| x.name.clone()),
                protocol_category: info.as_ref().map(|x| x.category.as_str().to_string()),
            }
        })
        .collect();

    let mut assets: Vec<AssetItem> = Vec::new();
    if let Some(p) = analysis.pnl.as_ref() {
        for a in &p.per_asset_net {
            if a.usd_value.abs() < f64::EPSILON {
                continue;
            }
            assets.push(AssetItem {
                address: asset_addr(&a.asset),
                symbol: Some(asset_symbol(&a.asset)),
                direction: if a.usd_value >= 0.0 {
                    "in".to_string()
                } else {
                    "out".to_string()
                },
                net_usd: a.usd_value,
            });
        }
    }

    let route: Vec<RouteItem> = s
        .economic_narrative
        .route
        .iter()
        .map(|step| RouteItem {
            input_asset: asset_symbol(&step.input_asset),
            output_asset: asset_symbol(&step.output_asset),
        })
        .collect();

    let signals = all_decision_signals(&view.signals);
    let execution_quality = execution_quality_block(execution_quality);

    AnalyticsResponse {
        tx_hash: tx_hash_hex(analysis.identity.tx_hash),
        chain_id: analysis.identity.chain_id.unwrap_or(1),
        block_number: analysis.identity.block_number,
        block_timestamp: analysis.identity.block_timestamp,
        status: if analysis.outcome.is_success() {
            super::decision::TxStatus::Success
        } else {
            super::decision::TxStatus::Reverted
        },
        initiator: addr_hex(&s.initiator),
        tx_class,
        intent: intent_label(s.intent).to_string(),
        strategy,
        topology: topology_label(&analysis.tx_class),
        confidence: analysis.confidence().score,
        funding: funding_label(analysis),
        is_composite: analysis.strategy().map(|s| s.is_composite).unwrap_or(false),
        economics: economics_full,
        structural,
        counterparties,
        assets,
        route,
        signals,
        gas: GasDetail {
            gas_used: analysis.gas.gas_used.to_string(),
            gas_price_gwei: u256_to_gwei_f64(
                analysis
                    .gas
                    .priority_fee_per_gas
                    .saturating_add(analysis.gas.base_fee.unwrap_or(alloy_primitives::U256::ZERO)),
            ),
            gas_cost_usd: analysis.pnl.as_ref().map(|p| p.gas_cost_usd).unwrap_or(0.0),
        },
        execution_quality,
    }
}
