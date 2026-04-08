//! Transaction Intelligence API response shape.
//!
//! Single DTO that the API exposes to the frontend. Built from pipeline outputs only;
//! no extra logs or debug fields.

use serde::Serialize;

use crate::asset_metadata::AssetMetadataMap;
use crate::engine::{AssetId, ExecutionOutcome, GasAccounting, Primitive, Transfer};
use crate::pnl::derived::{compute_derived, DerivedMetrics};
use crate::pnl::types::TransactionPnL;
use crate::registry::ProtocolRegistry;
use crate::registry_intent::{
    compose_intent_label, compute_registry_intent, CounterpartyCategory, RegistryIntent,
    RegistryIntentOutput, RoutingType,
};
use crate::semantic::{compute_routing_arbitrage_evidence, L7Hints, SemanticClassification};
use crate::stratergy_topology::{TopologyKind, TransactionClass};
use alloy_primitives::Address;

fn addr_hex(a: &Address) -> String {
    format!("0x{}", hex::encode(a.as_slice()))
}

fn asset_id_str(a: &AssetId) -> String {
    match a {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => format!("0x{}", hex::encode(addr.as_slice())),
        AssetId::Nft(addr, id) => {
            format!("0x{}#{}", hex::encode(addr.as_slice()), id)
        }
        AssetId::Erc1155(addr, id) => {
            format!("0x{}#{}", hex::encode(addr.as_slice()), id)
        }
    }
}

fn u256_str(u: &alloy_primitives::U256) -> String {
    u.to_string()
}

fn i256_str(i: &alloy_primitives::I256) -> String {
    i.to_string()
}

fn hash_hex(hash: [u8; 32]) -> String {
    format!("0x{}", hex::encode(hash))
}

/// Serialized under `core_strategy` for API stability; values approximate the removed narrative `CoreStrategy` enum.
fn economic_narrative_core_strategy_label(semantic: &SemanticClassification) -> String {
    let en = &semantic.economic_narrative;
    if en.liquidation_shaped {
        "Liquidation".to_string()
    } else if !en.profit.is_empty() {
        "Arbitrage".to_string()
    } else {
        match semantic.structural_profile.topology {
            TopologyKind::SingleExchange | TopologyKind::MultiExchange => "Swap".to_string(),
            TopologyKind::PureTransfer | TopologyKind::MultiTransfer => "TransferOnly".to_string(),
            TopologyKind::RoundTrip | TopologyKind::Complex => "MultiHopTrade".to_string(),
        }
    }
}

fn asset_metadata(
    asset: &AssetId,
    metadata_map: Option<&AssetMetadataMap>,
) -> (Option<String>, Option<String>) {
    metadata_map
        .and_then(|m| m.get(asset))
        .map(|m| (m.symbol.clone(), m.name.clone()))
        .unwrap_or((None, None))
}

fn direction_str(d: crate::registry_intent::Direction) -> &'static str {
    match d {
        crate::registry_intent::Direction::In => "In",
        crate::registry_intent::Direction::Out => "Out",
        crate::registry_intent::Direction::Both => "Both",
        crate::registry_intent::Direction::None => "None",
    }
}

fn intent_str(intent: RegistryIntent) -> String {
    match intent {
        RegistryIntent::CexInteraction(dir) => format!("CexInteraction({})", direction_str(dir)),
        RegistryIntent::BridgeInteraction(dir) => {
            format!("BridgeInteraction({})", direction_str(dir))
        }
        RegistryIntent::NftTrade => "NftTrade".to_string(),
        RegistryIntent::VaultInteraction(dir) => {
            format!("VaultInteraction({})", direction_str(dir))
        }
        RegistryIntent::LstInteraction(dir) => format!("LstInteraction({})", direction_str(dir)),
        RegistryIntent::LendingInteraction(dir) => {
            format!("LendingInteraction({})", direction_str(dir))
        }
        RegistryIntent::PerpsInteraction => "PerpsInteraction".to_string(),
        RegistryIntent::AggregatorRouted => "AggregatorRouted".to_string(),
        RegistryIntent::DexRouted => "DexRouted".to_string(),
    }
}

fn routing_str(routing: RoutingType) -> &'static str {
    match routing {
        RoutingType::Aggregator => "Aggregator",
        RoutingType::DirectDex => "DirectDex",
    }
}

// ---------------------------------------------------------------------------
// Overview & classification
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ClassificationDto {
    pub class: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topology: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supply: Option<String>,
}

#[derive(Serialize)]
pub struct OverviewDto {
    pub tx_hash: String,
    pub status: String,
    pub block_number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_timestamp: Option<u64>,
    pub classification: ClassificationDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_description: Option<String>,
}

// ---------------------------------------------------------------------------
// Strategy & semantic
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ActivatedStrategyDto {
    pub strategy: String,
    pub score: i32,
    pub activation_strength: i32,
}

#[derive(Serialize)]
pub struct StrategyScoreDto {
    pub strategy: String,
    pub score: i32,
    pub threshold: u32,
    pub activation_strength: i32,
    pub eligible: bool,
}

#[derive(Serialize)]
pub struct StrategyResultDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<ActivatedStrategyDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner_up: Option<ActivatedStrategyDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner_up_margin: Option<i32>,
    pub composite: bool,
    pub composite_complexity: String,
    pub hybrid: bool,
    pub ambiguous: bool,
    pub confidence: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ambiguity_reasons: Vec<String>,
    pub all_scores: Vec<StrategyScoreDto>,
}

#[derive(Serialize)]
pub struct EconomicMetaDto {
    pub capital_source: String,
    pub debt_lifecycle: String,
    pub market_interaction: String,
    pub liquidity_interaction: String,
}

/// Structured signals for swap vs arbitrage-style inference (protocol-agnostic).
#[derive(Serialize)]
pub struct RoutingEvidenceSignalsDto {
    pub multi_venue_raw: bool,
    pub distinct_exchange_hubs: usize,
    pub route_cycle: bool,
    pub cycle_product_reliable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle_edge_bps: Option<i64>,
    pub net_zero_relay_links_exchanges: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initiator_realized_pnl_positive: Option<bool>,
}

/// Evidence-backed routing vs arbitrage hypothesis (independent of collapsed topology).
#[derive(Serialize)]
pub struct RoutingEvidenceDto {
    pub hypothesis: String,
    pub hypothesis_confidence: String,
    pub arb_likelihood: f64,
    pub routing_likelihood: f64,
    pub arb_score: f64,
    pub routing_score: f64,
    pub signals: RoutingEvidenceSignalsDto,
}

#[derive(Serialize)]
pub struct SemanticDto {
    pub primary_primitive: String,
    pub initiator: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    pub confidence: String,
    pub strategy_result: StrategyResultDto,
    pub economic_meta: EconomicMetaDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routing_evidence: Option<RoutingEvidenceDto>,
}

// ---------------------------------------------------------------------------
// Economic narrative & summary
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct RouteStepDto {
    pub input_asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_asset_name: Option<String>,
    pub output_asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_asset_name: Option<String>,
}

#[derive(Serialize)]
pub struct ProfitItemDto {
    pub asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    pub amount: String,
}

#[derive(Serialize)]
pub struct CapitalModelDto {
    pub borrowed_capital: bool,
    pub external_capital_required: bool,
    pub atomic_closure: bool,
}

#[derive(Serialize)]
pub struct EconomicNarrativeDto {
    pub core_strategy: String,
    pub funding_strategy: String,
    pub capital_model: CapitalModelDto,
    pub supply_effect: String,
    pub route: Vec<RouteStepDto>,
    pub profit: Vec<ProfitItemDto>,
}

#[derive(Serialize)]
pub struct CounterpartyRoleDto {
    pub address: String,
    pub role: String,
}

#[derive(Serialize)]
pub struct EconomicSummaryDto {
    pub capital_cycle: bool,
    pub value_conserved: bool,
    pub counterparty_roles: Vec<CounterpartyRoleDto>,
    pub initiator_net_delta_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_recipient: Option<String>,
}

// ---------------------------------------------------------------------------
// Parties, flow, gas, transfers, primitives, execution graph
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct CounterpartyDetailDto {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_label: Option<String>,
}

#[derive(Serialize)]
pub struct PartiesDto {
    pub initiator: String,
    pub counterparties: Vec<CounterpartyDetailDto>,
}

#[derive(Serialize)]
pub struct FlowEntryDto {
    pub address: String,
    pub asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    pub gross_in: String,
    pub gross_out: String,
    pub net: String,
}

#[derive(Serialize)]
pub struct FlowDto {
    pub conserved: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conservation_warnings: Vec<String>,
    pub per_address_asset: Vec<FlowEntryDto>,
}

#[derive(Serialize)]
pub struct GasDto {
    pub gas_used: String,
    pub effective_gas_price_gwei: f64,
    pub proposer_reward_wei: String,
    pub burned_base_fee_wei: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas_cost_usd: Option<f64>,
}

#[derive(Serialize)]
pub struct TransferDto {
    pub from: String,
    pub to: String,
    pub asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    pub amount: String,
    pub execution_index: u32,
}

#[derive(Serialize)]
pub struct PrimitiveDto {
    pub kind: String,
    pub transfer_refs: Vec<usize>,
    pub involved_address_count: usize,
    pub involved_assets: Vec<String>,
}

#[derive(Serialize)]
pub struct ExecutionGraphDto {
    pub component_count: usize,
    pub largest_component_size: usize,
    pub has_cycle: bool,
}

// ---------------------------------------------------------------------------
// PnL (optional)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct AssetPnLDto {
    pub asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    pub net_amount: String,
    pub decimals: u8,
    pub price_used: f64,
    pub usd_value: f64,
    pub valuation_method: String,
    pub price_source: String,
    pub confidence: f64,
}

#[derive(Serialize)]
pub struct PnlDto {
    pub block_number: u64,
    pub block_timestamp: u64,
    pub net_balance_change_usd: f64,
    pub realized_pnl_usd: f64,
    pub execution_pnl_usd: f64,
    pub unrealized_pnl_usd: f64,
    pub execution_capital_deployed_usd: f64,
    pub is_closed_cycle: bool,
    pub gas_cost_usd: f64,
    pub flash_loan_fees_usd: f64,
    pub proposer_payment_usd: f64,
    pub contains_open_exposure: bool,
    pub contains_new_debt: bool,
    pub valuation_confidence_score: f64,
    pub valuation_confidence_tier: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub valuation_warnings: Vec<String>,
    pub per_asset_net: Vec<AssetPnLDto>,
}

// ---------------------------------------------------------------------------
// Derived (optional)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ProfitAssetDto {
    pub asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    pub amount_usd: f64,
}

#[derive(Serialize)]
pub struct DerivedDto {
    pub net_pnl_after_gas_usd: f64,
    pub profitable_after_gas: bool,
    pub gas_efficiency_ratio: f64,
    pub total_cost_usd: f64,
    pub net_after_all_costs_usd: f64,
    pub capital_deployed_usd: f64,
    pub roi_decimal: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub return_on_fees: Option<f64>,
    pub risk_flags: Vec<String>,
    pub atomic_closure: bool,
    pub funding_type: String,
    pub short_description: String,
    pub complexity_tier: String,
    pub hop_count: u32,
    pub composite: bool,
    pub hybrid: bool,
    pub ambiguous: bool,
    pub route_path: String,
    pub profit_by_asset_usd: Vec<ProfitAssetDto>,
    pub execution_summary: String,
    pub execution_result: String,
    pub is_arbitrage_like: bool,
    pub is_flashloan_backed: bool,
    pub is_failed_attempt: bool,
}

// ---------------------------------------------------------------------------
// Execution quality (optional)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ExecutionQualityDto {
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reason_codes: Vec<String>,
}

#[derive(Serialize)]
pub struct IntentScoreDto {
    pub intent: String,
    pub confidence: f32,
}

#[derive(Serialize)]
pub struct RegistryCounterpartyDto {
    pub address: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_label: Option<String>,
    pub role: String,
    pub direction: String,
}

#[derive(Serialize)]
pub struct RegistryIntentDto {
    pub composed_intent: String,
    pub intents: Vec<IntentScoreDto>,
    pub categories_hit: Vec<String>,
    pub category_transitions: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dominant_category: Option<String>,
    pub counterparties: Vec<RegistryCounterpartyDto>,
    pub registry_version: String,
    pub registry_hash: String,
    pub registry_address_count: usize,
}

// ---------------------------------------------------------------------------
// Root response
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct TransactionIntelligenceResponse {
    pub overview: OverviewDto,
    pub semantic: SemanticDto,
    pub economic_narrative: EconomicNarrativeDto,
    pub economic_summary: EconomicSummaryDto,
    pub parties: PartiesDto,
    pub flow: FlowDto,
    pub gas: GasDto,
    pub transfers: Vec<TransferDto>,
    pub primitives: Vec<PrimitiveDto>,
    pub execution_graph: ExecutionGraphDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnl: Option<PnlDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived: Option<DerivedDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_quality: Option<ExecutionQualityDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry_intent: Option<RegistryIntentDto>,
}

// ---------------------------------------------------------------------------
// Builder
// ---------------------------------------------------------------------------

fn classification_dto(class: &TransactionClass) -> ClassificationDto {
    match class {
        TransactionClass::EconomicStrategy(s) => ClassificationDto {
            class: "EconomicStrategy".to_string(),
            topology: Some(format!("{:?}", s.topology)),
            outcome: Some(format!("{:?}", s.outcome)),
            supply: Some(format!("{:?}", s.supply)),
        },
        TransactionClass::SystemOperation(_k) => ClassificationDto {
            class: "SystemOperation".to_string(),
            topology: None,
            outcome: None,
            supply: None,
        },
    }
}

fn routing_evidence_dto(
    flow_state: &crate::engine::FlowState,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    pnl: Option<&TransactionPnL>,
) -> Option<RoutingEvidenceDto> {
    let ev = compute_routing_arbitrage_evidence(
        flow_state,
        primitives,
        &semantic.economic_narrative.route,
        semantic.initiator,
        pnl.map(|p| p.realized_pnl_usd > 1e-9),
        |a| crate::pnl::price::constants::KNOWN_DECIMALS.get(a).copied(),
    )?;
    let denom = ev.arb_score + ev.routing_score;
    let routing_likelihood = if denom > 0.0 {
        (ev.routing_score / denom).clamp(0.0, 1.0)
    } else {
        0.5
    };
    Some(RoutingEvidenceDto {
        hypothesis: ev.hypothesis.clone(),
        hypothesis_confidence: ev.hypothesis_confidence.clone(),
        arb_likelihood: ev.arb_likelihood,
        routing_likelihood,
        arb_score: ev.arb_score,
        routing_score: ev.routing_score,
        signals: RoutingEvidenceSignalsDto {
            multi_venue_raw: ev.multi_venue_raw,
            distinct_exchange_hubs: ev.distinct_exchange_hubs,
            route_cycle: ev.route_cycle,
            cycle_product_reliable: ev.cycle_product_reliable,
            cycle_edge_bps: ev.cycle_edge_bps,
            net_zero_relay_links_exchanges: ev.net_zero_relay_links_exchanges,
            initiator_realized_pnl_positive: ev.initiator_realized_pnl_positive,
        },
    })
}

fn strategy_result_dto(semantic: &SemanticClassification) -> StrategyResultDto {
    let sr = &semantic.strategy_result;
    let mut sorted: Vec<_> = sr.activated.iter().collect();
    sorted.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
    let primary = sr.primary.as_ref().map(|a| ActivatedStrategyDto {
        strategy: format!("{:?}", a.strategy),
        score: a.score,
        activation_strength: a.activation_strength,
    });
    let (runner_up, runner_up_margin) = sorted
        .get(1)
        .map(|a| {
            let margin = sorted[0].activation_strength - a.activation_strength;
            (
                Some(ActivatedStrategyDto {
                    strategy: format!("{:?}", a.strategy),
                    score: a.score,
                    activation_strength: a.activation_strength,
                }),
                Some(margin),
            )
        })
        .unwrap_or((None, None));
    let all_scores: Vec<StrategyScoreDto> = sr
        .all_scores
        .iter()
        .map(|s| StrategyScoreDto {
            strategy: format!("{:?}", s.strategy),
            score: s.score,
            threshold: s.threshold,
            activation_strength: s.activation_strength,
            eligible: s.eligible,
        })
        .collect();
    StrategyResultDto {
        primary,
        runner_up,
        runner_up_margin,
        composite: sr.composite,
        composite_complexity: format!("{:?}", sr.composite_complexity),
        hybrid: sr.hybrid,
        ambiguous: sr.ambiguous,
        confidence: format!("{:?}", sr.confidence),
        ambiguity_reasons: sr
            .ambiguity_reasons
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        all_scores,
    }
}

fn derived_dto_from_metrics(d: &DerivedMetrics, metadata_map: Option<&AssetMetadataMap>) -> DerivedDto {
    DerivedDto {
        net_pnl_after_gas_usd: d.net_pnl_after_gas_usd,
        profitable_after_gas: d.profitable_after_gas,
        gas_efficiency_ratio: d.gas_efficiency_ratio,
        total_cost_usd: d.total_cost_usd,
        net_after_all_costs_usd: d.net_after_all_costs_usd,
        capital_deployed_usd: d.capital_deployed_usd,
        roi_decimal: d.roi_decimal,
        return_on_fees: d.return_on_fees,
        risk_flags: d.risk_flags.clone(),
        atomic_closure: d.atomic_closure,
        funding_type: d.funding_type.clone(),
        short_description: d.short_description.clone(),
        complexity_tier: format!("{}", d.complexity_tier),
        hop_count: d.hop_count,
        composite: d.composite,
        hybrid: d.hybrid,
        ambiguous: d.ambiguous,
        route_path: d.route_path.clone(),
        profit_by_asset_usd: d
            .profit_by_asset_usd
            .iter()
            .map(|p| ProfitAssetDto {
                asset: asset_id_str(&p.asset),
                asset_symbol: asset_metadata(&p.asset, metadata_map).0,
                asset_name: asset_metadata(&p.asset, metadata_map).1,
                amount_usd: p.amount_usd,
            })
            .collect(),
        execution_summary: d.execution_summary.clone(),
        execution_result: format!("{:?}", d.execution_result),
        is_arbitrage_like: d.is_arbitrage_like,
        is_flashloan_backed: d.is_flashloan_backed,
        is_failed_attempt: d.is_failed_attempt,
    }
}

fn funding_strategy_string(f: &crate::FundingStrategy) -> String {
    match f {
        crate::FundingStrategy::None => "None".to_string(),
        crate::FundingStrategy::PreFunded => "PreFunded".to_string(),
        crate::FundingStrategy::FlashLoan {
            asset,
            borrowed,
            repaid,
            fee,
        } => {
            format!(
                "FlashLoan(asset={}, borrowed={}, repaid={}, fee={})",
                asset_id_str(asset),
                borrowed,
                repaid,
                fee
            )
        }
        crate::FundingStrategy::Mixed => "Mixed".to_string(),
    }
}

/// Build the full API response from pipeline outputs.
///
/// Counterparties are enriched with protocol names, categories, and per-contract labels.
///
/// When `execution_quality` is `Some`, it is used directly. When `None` and `pnl` is present,
/// execution quality is computed synchronously (without reference prices).
pub fn build_response(
    tx_hash: &str,
    outcome: &ExecutionOutcome,
    gas: &GasAccounting,
    transfers: &[Transfer],
    flow_state: &crate::engine::FlowState,
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    class: &TransactionClass,
    block_timestamp: Option<u64>,
    pnl: Option<&TransactionPnL>,
    raw_block_number: u64,
    registry: &dyn ProtocolRegistry,
    execution_quality: Option<crate::pnl::ExecutionQuality>,
    asset_metadata_map: Option<&AssetMetadataMap>,
) -> TransactionIntelligenceResponse {
    let status = match outcome {
        ExecutionOutcome::Success { .. } => "Success",
        ExecutionOutcome::Reverted { .. } => "Reverted",
    };

    let derived_dto = pnl.map(|p| {
        let d = compute_derived(p, semantic, gas, outcome);
        derived_dto_from_metrics(&d, asset_metadata_map)
    });
    let overview = OverviewDto {
        tx_hash: tx_hash.to_string(),
        status: status.to_string(),
        block_number: raw_block_number,
        block_timestamp: block_timestamp.or_else(|| pnl.map(|p| p.block_timestamp)),
        classification: classification_dto(class),
        short_description: derived_dto.as_ref().map(|d| d.short_description.clone()),
    };

    let semantic_dto = SemanticDto {
        primary_primitive: format!("{:?}", semantic.primitive),
        initiator: addr_hex(&semantic.initiator),
        strategy: semantic
            .semantic_strategy
            .as_ref()
            .map(|s| format!("{:?}", s)),
        confidence: format!("{:?}", semantic.decision_confidence),
        strategy_result: strategy_result_dto(semantic),
        economic_meta: EconomicMetaDto {
            capital_source: format!("{:?}", semantic.economic_meta.capital_source),
            debt_lifecycle: format!("{:?}", semantic.economic_meta.debt_lifecycle),
            market_interaction: format!("{:?}", semantic.economic_meta.market_interaction),
            liquidity_interaction: format!("{:?}", semantic.economic_meta.liquidity_interaction),
        },
        routing_evidence: routing_evidence_dto(flow_state, primitives, semantic, pnl),
    };

    let en = &semantic.economic_narrative;
    let economic_narrative = EconomicNarrativeDto {
        core_strategy: economic_narrative_core_strategy_label(semantic),
        funding_strategy: funding_strategy_string(&en.strategy.funding_strategy),
        capital_model: CapitalModelDto {
            borrowed_capital: en.strategy.capital_model.borrowed_capital,
            external_capital_required: en.strategy.capital_model.external_capital_required,
            atomic_closure: en.strategy.capital_model.atomic_closure,
        },
        supply_effect: format!("{:?}", en.strategy.supply_effect),
        route: en
            .route
            .iter()
            .map(|s| {
                let (input_asset_symbol, input_asset_name) =
                    asset_metadata(&s.input_asset, asset_metadata_map);
                let (output_asset_symbol, output_asset_name) =
                    asset_metadata(&s.output_asset, asset_metadata_map);
                RouteStepDto {
                    input_asset: asset_id_str(&s.input_asset),
                    input_asset_symbol,
                    input_asset_name,
                    output_asset: asset_id_str(&s.output_asset),
                    output_asset_symbol,
                    output_asset_name,
                }
            })
            .collect(),
        profit: en
            .profit
            .iter()
            .map(|p| {
                let (asset_symbol, asset_name) = asset_metadata(&p.asset, asset_metadata_map);
                ProfitItemDto {
                    asset: asset_id_str(&p.asset),
                    asset_symbol,
                    asset_name,
                    amount: i256_str(&p.amount),
                }
            })
            .collect(),
    };

    let es = &semantic.economic_summary;
    let economic_summary = EconomicSummaryDto {
        capital_cycle: es.capital_cycle,
        value_conserved: es.value_conserved,
        counterparty_roles: es
            .counterparty_roles
            .iter()
            .map(|(addr, role)| CounterpartyRoleDto {
                address: addr_hex(addr),
                role: format!("{:?}", role),
            })
            .collect(),
        initiator_net_delta_count: es.initiator_net_delta.len(),
        primary_recipient: es.primary_recipient.as_ref().map(addr_hex),
    };

    let parties = PartiesDto {
        initiator: addr_hex(&semantic.initiator),
        counterparties: semantic
            .counterparty_addresses
            .iter()
            .map(|addr| {
                let enrichment = registry.lookup_protocol(addr);
                CounterpartyDetailDto {
                    address: addr_hex(addr),
                    protocol_id: enrichment.as_ref().map(|p| p.id.0.clone()),
                    protocol_name: enrichment.as_ref().map(|p| p.name.clone()),
                    protocol_category: enrichment.as_ref().map(|p| p.category.as_str().to_string()),
                    contract_label: enrichment.as_ref().and_then(|p| p.contract_label.clone()),
                }
            })
            .collect(),
    };

    let mut flow_entries: Vec<FlowEntryDto> = flow_state
        .per_address_asset
        .iter()
        .map(|((addr, asset), e)| {
            let (asset_symbol, asset_name) = asset_metadata(asset, asset_metadata_map);
            FlowEntryDto {
                address: addr_hex(addr),
                asset: asset_id_str(asset),
                asset_symbol,
                asset_name,
                gross_in: u256_str(&e.gross_in),
                gross_out: u256_str(&e.gross_out),
                net: i256_str(&e.net),
            }
        })
        .collect();
    flow_entries.sort_by(|a, b| a.address.cmp(&b.address).then(a.asset.cmp(&b.asset)));

    let flow = FlowDto {
        conserved: flow_state.conservation_warnings.is_empty(),
        conservation_warnings: flow_state.conservation_warnings.clone(),
        per_address_asset: flow_entries,
    };

    let effective_wei = gas
        .base_fee
        .map(|b| b.saturating_add(gas.priority_fee_per_gas))
        .unwrap_or(gas.priority_fee_per_gas);
    let effective_gwei = if gas.gas_used.is_zero() {
        0.0
    } else {
        effective_wei.to_string().parse::<f64>().unwrap_or(0.0) / 1e9
    };
    let gas_dto = GasDto {
        gas_used: gas.gas_used.to_string(),
        effective_gas_price_gwei: effective_gwei,
        proposer_reward_wei: gas.proposer_reward.to_string(),
        burned_base_fee_wei: gas.burned_base_fee.to_string(),
        gas_cost_usd: pnl.map(|p| p.gas_cost_usd),
    };

    let transfers_dto: Vec<TransferDto> = transfers
        .iter()
        .map(|t| {
            let (asset_symbol, asset_name) = asset_metadata(&t.asset, asset_metadata_map);
            TransferDto {
                from: addr_hex(&t.from),
                to: addr_hex(&t.to),
                asset: asset_id_str(&t.asset),
                asset_symbol,
                asset_name,
                amount: u256_str(&t.amount),
                execution_index: t.execution_index,
            }
        })
        .collect();

    let primitives_dto: Vec<PrimitiveDto> = primitives
        .iter()
        .map(|p| PrimitiveDto {
            kind: format!("{:?}", p.kind),
            transfer_refs: p.transfer_refs.iter().map(|r| r.0).collect(),
            involved_address_count: p.involved_addresses.len(),
            involved_assets: p.involved_assets.iter().map(asset_id_str).collect(),
        })
        .collect();

    let eg = &semantic.execution_graph;
    let execution_graph = ExecutionGraphDto {
        component_count: eg.component_count,
        largest_component_size: eg.largest_component_size,
        has_cycle: eg.has_cycle,
    };

    let pnl_dto = pnl.map(|p| PnlDto {
        block_number: p.block_number,
        block_timestamp: p.block_timestamp,
        net_balance_change_usd: p.net_balance_change_usd,
        realized_pnl_usd: p.realized_pnl_usd,
        execution_pnl_usd: p.execution_pnl_usd,
        unrealized_pnl_usd: p.unrealized_pnl_usd,
        execution_capital_deployed_usd: p.execution_capital_deployed_usd,
        is_closed_cycle: p.is_closed_cycle,
        gas_cost_usd: p.gas_cost_usd,
        flash_loan_fees_usd: p.flash_loan_fees_usd,
        proposer_payment_usd: p.proposer_payment_usd,
        contains_open_exposure: p.contains_open_exposure,
        contains_new_debt: p.contains_new_debt,
        valuation_confidence_score: p.valuation_confidence.score,
        valuation_confidence_tier: format!("{:?}", p.valuation_confidence.tier),
        valuation_warnings: p.valuation_warnings.clone(),
        per_asset_net: p
            .per_asset_net
            .iter()
            .map(|a| {
                let (asset_symbol, asset_name) = asset_metadata(&a.asset, asset_metadata_map);
                AssetPnLDto {
                    asset: asset_id_str(&a.asset),
                    asset_symbol,
                    asset_name,
                    net_amount: i256_str(&a.net_amount),
                    decimals: a.decimals,
                    price_used: a.price_used,
                    usd_value: a.usd_value,
                    valuation_method: format!("{:?}", a.valuation_method),
                    price_source: format!("{:?}", a.price_source),
                    confidence: a.confidence,
                }
            })
            .collect(),
    });

    let execution_quality_dto = pnl.map(|p| {
        let eq = execution_quality.unwrap_or_else(|| {
            crate::pnl::execution_quality::compute_execution_quality(
                p,
                transfers,
                semantic.initiator,
                Some(registry),
            )
        });
        ExecutionQualityDto {
            price_improvement_bps: eq.price_improvement_bps,
            realized_slippage_bps: eq.realized_slippage_bps,
            liquidity_utilization_ratio: eq.liquidity_utilization_ratio,
            venue_concentration_hhi: eq.venue_concentration_hhi,
            gas_to_gross_alpha_ratio: eq.gas_to_gross_alpha_ratio,
            net_alpha_retention_pct: eq.net_alpha_retention_pct,
            capital_efficiency: eq.capital_efficiency,
            peak_capital_at_risk_usd: eq.peak_capital_at_risk_usd,
            gas_competitiveness_percentile: eq.gas_competitiveness_percentile,
            reason_codes: eq.reason_codes,
        }
    });

    let l7_for_intent = pnl.map(L7Hints::from);
    let registry_intent_output: RegistryIntentOutput = compute_registry_intent(
        registry,
        transfers,
        flow_state,
        semantic.initiator,
        primitives,
        semantic,
        l7_for_intent.as_ref(),
    );
    let mut categories_hit: Vec<String> = registry_intent_output
        .signals
        .categories_hit
        .iter()
        .map(|c| c.as_str().to_string())
        .collect();
    categories_hit.sort();

    let mut category_transitions: Vec<(String, String)> = registry_intent_output
        .signals
        .category_transitions
        .iter()
        .map(|(a, b)| (a.as_str().to_string(), b.as_str().to_string()))
        .collect();
    category_transitions.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

    let composed_intent = compose_intent_label(
        semantic.semantic_strategy,
        &registry_intent_output.intents,
    );
    let registry_intent = Some(RegistryIntentDto {
        composed_intent,
        intents: registry_intent_output
            .intents
            .iter()
            .map(|s| IntentScoreDto {
                intent: intent_str(s.intent),
                confidence: s.confidence,
            })
            .collect(),
        categories_hit,
        category_transitions,
        routing: registry_intent_output
            .signals
            .routing
            .map(routing_str)
            .map(str::to_string),
        dominant_category: registry_intent_output
            .signals
            .dominant_category
            .map(|c| c.as_str().to_string()),
        counterparties: registry_intent_output
            .signals
            .counterparties
            .iter()
            .map(|c| RegistryCounterpartyDto {
                address: addr_hex(&c.address),
                category: match c.category {
                    CounterpartyCategory::Known(cat) => format!("Known({})", cat.as_str()),
                    CounterpartyCategory::Unknown => "Unknown".to_string(),
                },
                protocol_name: c.protocol_name.clone(),
                contract_label: c.contract_label.clone(),
                role: format!("{:?}", c.role),
                direction: direction_str(c.direction).to_string(),
            })
            .collect(),
        registry_version: registry_intent_output.registry_meta.version,
        registry_hash: hash_hex(registry_intent_output.registry_meta.hash),
        registry_address_count: registry_intent_output.registry_meta.address_count,
    });

    TransactionIntelligenceResponse {
        overview,
        semantic: semantic_dto,
        economic_narrative,
        economic_summary,
        parties,
        flow,
        gas: gas_dto,
        transfers: transfers_dto,
        primitives: primitives_dto,
        execution_graph,
        pnl: pnl_dto,
        derived: derived_dto,
        execution_quality: execution_quality_dto,
        registry_intent,
    }
}
