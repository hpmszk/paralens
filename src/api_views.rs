use alloy_primitives::Address;
use serde::Serialize;

use crate::decision::{ActionType, EdgeClass, FailureMode, TxDecisionView};
use crate::engine::{AssetId, ExecutionOutcome, FlowState, GasAccounting, Primitive, Transfer};
use crate::TxAnalysis;
use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;
use crate::registry::ProtocolRegistry;
use crate::registry_intent::compute_registry_intent;
use crate::semantic::SemanticClassification;
use crate::stratergy_topology::TransactionClass;

fn addr_hex(a: &Address) -> String {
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

fn asset_address(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "native".to_string(),
        AssetId::Erc20(addr) | AssetId::Nft(addr, _) | AssetId::Erc1155(addr, _) => {
            format!("0x{}", hex::encode(addr.as_slice()))
        }
    }
}

fn chain_id_for(chain: &str) -> u64 {
    if chain.eq_ignore_ascii_case("ethereum") {
        1
    } else {
        0
    }
}

fn status_for(outcome: &ExecutionOutcome) -> &'static str {
    if outcome.is_success() {
        "success"
    } else {
        "failed"
    }
}

fn strategy_for(semantic: &SemanticClassification) -> &'static str {
    match semantic.semantic_strategy {
        Some(crate::SemanticStrategy::SpotTrade) => "swap",
        Some(crate::SemanticStrategy::Arbitrage) => "arbitrage",
        Some(crate::SemanticStrategy::FlashLoanArbitrage) => "flash_loan_arbitrage",
        Some(crate::SemanticStrategy::Liquidation) => "liquidation",
        Some(crate::SemanticStrategy::FlashLoanLiquidation) => "flash_loan_liquidation",
        Some(crate::SemanticStrategy::FlashLoanLeverage) => "flash_loan_leverage",
        Some(crate::SemanticStrategy::LeverageLoop) => "leverage_loop",
        Some(crate::SemanticStrategy::LiquidityProvision) => "liquidity_provision",
        Some(crate::SemanticStrategy::LiquidityRemoval) => "liquidity_removal",
        Some(crate::SemanticStrategy::Borrow) => "borrow",
        Some(crate::SemanticStrategy::Repay) => "repay",
        Some(crate::SemanticStrategy::Wrap) => "wrap",
        Some(crate::SemanticStrategy::Unwrap) => "unwrap",
        Some(crate::SemanticStrategy::OneSidedOutflow) => "one_sided_outflow",
        _ => "unknown",
    }
}

fn complexity_for(derived: Option<&DerivedMetrics>) -> &'static str {
    match derived.map(|d| d.complexity_tier) {
        Some(crate::pnl::derived::ComplexityTier::Simple) => "low",
        Some(crate::pnl::derived::ComplexityTier::Moderate) => "medium",
        Some(crate::pnl::derived::ComplexityTier::High) => "high",
        None => "medium",
    }
}

fn canonical_intent_for(intent: crate::decision::CanonicalIntent) -> &'static str {
    match intent {
        crate::decision::CanonicalIntent::Transfer => "transfer",
        crate::decision::CanonicalIntent::Swap => "swap",
        crate::decision::CanonicalIntent::Bridge => "bridge",
        crate::decision::CanonicalIntent::ProvideLiquidity => "add_liquidity",
        crate::decision::CanonicalIntent::WithdrawLiquidity => "remove_liquidity",
        crate::decision::CanonicalIntent::Borrow => "borrow",
        crate::decision::CanonicalIntent::Repay => "repay",
        crate::decision::CanonicalIntent::PositionManage => "manage_position",
        crate::decision::CanonicalIntent::Extract => "extract",
        crate::decision::CanonicalIntent::Unknown => "unknown",
    }
}

fn topology_for(class: &TransactionClass) -> String {
    match class {
        TransactionClass::EconomicStrategy(s) => match s.topology {
            crate::TopologyKind::PureTransfer => "pure_transfer".to_string(),
            crate::TopologyKind::MultiTransfer => "multi_transfer".to_string(),
            crate::TopologyKind::SingleExchange => "single_exchange".to_string(),
            crate::TopologyKind::MultiExchange => "multi_exchange".to_string(),
            crate::TopologyKind::RoundTrip => "round_trip".to_string(),
            crate::TopologyKind::Complex => "complex".to_string(),
        },
        TransactionClass::SystemOperation(_) => "system_operation".to_string(),
    }
}

#[derive(Serialize)]
pub struct DecisionApiResponse {
    pub tx: DecisionTx,
    pub classification: DecisionClassification,
    pub entities: DecisionEntities,
    pub economics: DecisionEconomics,
    pub decision: DecisionSection,
    pub signals: Vec<DecisionSignalItem>,
    pub persona: DecisionPersona,
}

#[derive(Serialize)]
pub struct DecisionTx {
    pub hash: String,
    pub chain_id: u64,
    pub block: u64,
    pub timestamp: u64,
    pub status: String,
}

#[derive(Serialize)]
pub struct DecisionClassification {
    pub intent: String,
    pub strategy: String,
    pub topology: String,
    pub complexity: String,
}

#[derive(Serialize)]
pub struct DecisionEntities {
    pub initiator: String,
    pub counterparties: Vec<DecisionCounterparty>,
    pub assets: Vec<DecisionAsset>,
}

#[derive(Serialize)]
pub struct DecisionCounterparty {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub category: String,
    pub role: String,
}

#[derive(Serialize)]
pub struct DecisionAsset {
    pub symbol: String,
    pub address: String,
    pub direction: String,
}

#[derive(Serialize)]
pub struct DecisionEconomics {
    pub capital_deployed_usd: f64,
    pub realized_pnl_usd: f64,
    pub gas_usd: f64,
    pub net_after_all_costs_usd: f64,
    pub roi_bps: f64,
}

#[derive(Serialize)]
pub struct DecisionSection {
    pub action: String,
    pub edge_class: String,
    pub verdict: String,
    pub confidence: f64,
    pub reason: String,
}

#[derive(Serialize)]
pub struct DecisionSignalItem {
    #[serde(rename = "type")]
    pub signal_type: String,
    pub strength: f64,
    pub title: String,
}

#[derive(Serialize)]
pub struct DecisionPersona {
    #[serde(rename = "type")]
    pub persona_type: String,
    pub confidence: f64,
}

#[derive(Serialize)]
pub struct AnalystApiResponse {
    pub strategy_breakdown: AnalystStrategyBreakdown,
    pub flow: AnalystFlow,
    pub routing: AnalystRouting,
    pub economic_model: AnalystEconomicModel,
    pub execution_quality: AnalystExecutionQuality,
    pub risk_model: AnalystRiskModel,
    pub short_description: String,
}

#[derive(Serialize)]
pub struct AnalystStrategyBreakdown {
    pub primary: String,
    pub primary_score: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner_up: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner_up_score: Option<i32>,
    pub confidence: String,
    pub composite: bool,
}

#[derive(Serialize)]
pub struct AnalystFlow {
    pub components: usize,
    pub transfers: usize,
    pub has_cycle: bool,
    pub hop_count: u32,
    pub conserved: bool,
}

#[derive(Serialize)]
pub struct AnalystRouting {
    pub hypothesis: String,
    pub confidence: f64,
    pub multi_venue: bool,
    pub venue: String,
}

#[derive(Serialize)]
pub struct AnalystEconomicModel {
    pub capital_source: String,
    pub funding_type: String,
    pub market_interaction: String,
    pub liquidity_interaction: String,
    pub is_closed_cycle: bool,
}

#[derive(Serialize)]
pub struct AnalystExecutionQuality {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_improvement_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_slippage_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capital_efficiency: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_capital_at_risk_usd: Option<f64>,
    pub reason_codes: Vec<String>,
}

#[derive(Serialize)]
pub struct AnalystRiskModel {
    pub risk_score: f64,
    pub anomaly_score: f64,
    pub confidence_penalty_applied: bool,
}

#[derive(Serialize)]
pub struct EvidenceApiResponse {
    pub transfers: Vec<EvidenceTransfer>,
    pub primitives: Vec<EvidencePrimitive>,
    pub execution_graph: EvidenceExecutionGraph,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnl: Option<EvidencePnl>,
    pub gas: EvidenceGas,
    pub registry_intent: EvidenceRegistryIntent,
}

#[derive(Serialize)]
pub struct EvidenceTransfer {
    pub from: String,
    pub to: String,
    pub asset: String,
    pub amount: String,
    pub execution_index: u32,
}

#[derive(Serialize)]
pub struct EvidencePrimitive {
    pub kind: String,
    pub transfer_refs: Vec<usize>,
    pub involved_address_count: usize,
    pub involved_assets: Vec<String>,
}

#[derive(Serialize)]
pub struct EvidenceExecutionGraph {
    pub component_count: usize,
    pub largest_component_size: usize,
    pub has_cycle: bool,
}

#[derive(Serialize)]
pub struct EvidencePnl {
    pub net_balance_change_usd: f64,
    pub realized_pnl_usd: f64,
    pub execution_pnl_usd: f64,
    pub unrealized_pnl_usd: f64,
    pub execution_capital_deployed_usd: f64,
    pub gas_cost_usd: f64,
    pub flash_loan_fees_usd: f64,
}

#[derive(Serialize)]
pub struct EvidenceGas {
    pub gas_used: String,
    pub proposer_reward_wei: String,
    pub burned_base_fee_wei: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas_usd: Option<f64>,
}

#[derive(Serialize)]
pub struct EvidenceRegistryIntent {
    pub composed_intent: String,
    pub categories_hit: Vec<String>,
}

pub fn build_decision_api_response(
    tx_hash: &str,
    chain: &str,
    block_number: u64,
    block_timestamp: Option<u64>,
    outcome: &ExecutionOutcome,
    semantic: &SemanticClassification,
    class: &TransactionClass,
    pnl: Option<&TransactionPnL>,
    derived: Option<&DerivedMetrics>,
    decision_view: &TxDecisionView,
    registry: &dyn ProtocolRegistry,
) -> DecisionApiResponse {
    let counterparties = semantic
        .counterparty_addresses
        .iter()
        .map(|addr| {
            let info = registry.lookup_protocol(addr);
            DecisionCounterparty {
                address: addr_hex(addr),
                label: info.as_ref().map(|x| x.name.clone()),
                category: info
                    .as_ref()
                    .map(|x| x.category.as_str().to_string())
                    .unwrap_or_else(|| "unknown".to_string()),
                role: semantic
                    .economic_summary
                    .counterparty_roles
                    .iter()
                    .find(|(a, _)| a == addr)
                    .map(|(_, r)| format!("{r:?}").to_lowercase())
                    .unwrap_or_else(|| "unknown".to_string()),
            }
        })
        .collect::<Vec<_>>();

    let mut assets = Vec::new();
    if let Some(p) = pnl {
        for a in &p.per_asset_net {
            if a.usd_value.abs() < f64::EPSILON {
                continue;
            }
            assets.push(DecisionAsset {
                symbol: asset_symbol(&a.asset),
                address: asset_address(&a.asset),
                direction: if a.usd_value >= 0.0 {
                    "in".to_string()
                } else {
                    "out".to_string()
                },
            });
        }
    }

    let (capital, realized, gas_usd, net, roi_bps) = if let Some(d) = derived {
        (
            d.capital_deployed_usd,
            pnl.map(|p| p.realized_pnl_usd).unwrap_or(d.net_after_all_costs_usd),
            pnl.map(|p| p.gas_cost_usd).unwrap_or(0.0),
            d.net_after_all_costs_usd,
            d.roi_decimal * 10_000.0,
        )
    } else if let Some(p) = pnl {
        (
            p.execution_capital_deployed_usd,
            p.realized_pnl_usd,
            p.gas_cost_usd,
            p.realized_pnl_usd,
            0.0,
        )
    } else {
        (0.0, 0.0, 0.0, 0.0, 0.0)
    };

    let action = match decision_view.final_decision.action {
        ActionType::Ignore => "ignore",
        ActionType::Monitor => "monitor",
        ActionType::RiskAlert => "fade",
    };
    let edge_class = match decision_view.economic_verdict.edge_class {
        EdgeClass::None => "none",
        EdgeClass::Weak => "weak",
        EdgeClass::Copyable | EdgeClass::HighConviction => "alpha",
    };
    let verdict = match decision_view.economic_verdict.failure_mode {
        FailureMode::NoAlpha => "no_alpha",
        FailureMode::GasLoss => "gas_loss",
        FailureMode::ValuationUncertain => "valuation_uncertain",
        FailureMode::None => "edge_detected",
    };

    let mut signals = Vec::new();
    signals.push(DecisionSignalItem {
        signal_type: format!("{:?}", decision_view.signals.primary.kind).to_lowercase(),
        strength: decision_view.signals.primary.strength,
        title: decision_view.signals.primary.title.clone(),
    });
    for s in &decision_view.signals.secondary {
        signals.push(DecisionSignalItem {
            signal_type: format!("{:?}", s.kind).to_lowercase(),
            strength: s.strength,
            title: s.title.clone(),
        });
    }

    DecisionApiResponse {
        tx: DecisionTx {
            hash: tx_hash.to_string(),
            chain_id: chain_id_for(chain),
            block: block_number,
            timestamp: block_timestamp.unwrap_or(0),
            status: status_for(outcome).to_string(),
        },
        classification: DecisionClassification {
            intent: canonical_intent_for(decision_view.intent).to_string(),
            strategy: strategy_for(semantic).to_string(),
            topology: topology_for(class),
            complexity: complexity_for(derived).to_string(),
        },
        entities: DecisionEntities {
            initiator: addr_hex(&semantic.initiator),
            counterparties,
            assets,
        },
        economics: DecisionEconomics {
            capital_deployed_usd: capital,
            realized_pnl_usd: realized,
            gas_usd,
            net_after_all_costs_usd: net,
            roi_bps,
        },
        decision: DecisionSection {
            action: action.to_string(),
            edge_class: edge_class.to_string(),
            verdict: verdict.to_string(),
            confidence: decision_view.final_decision.confidence,
            reason: decision_view.final_decision.reasoning.clone(),
        },
        signals,
        persona: DecisionPersona {
            persona_type: "unspecified".to_string(),
            confidence: semantic.intent_confidence,
        },
    }
}

pub fn build_analyst_api_response(
    semantic: &SemanticClassification,
    flow: &FlowState,
    transfers: &[Transfer],
    pnl: Option<&TransactionPnL>,
    derived: Option<&DerivedMetrics>,
    decision_view: &TxDecisionView,
    execution_quality: Option<&crate::pnl::ExecutionQuality>,
) -> AnalystApiResponse {
    let sr = &semantic.strategy_result;
    let mut activated = sr.activated.clone();
    activated.sort_by(|a, b| b.score.cmp(&a.score));
    let primary = activated
        .first()
        .map(|s| format!("{:?}", s.strategy).to_lowercase())
        .unwrap_or_else(|| "unknown".to_string());
    let primary_score = activated.first().map(|s| s.score).unwrap_or(0);
    let runner_up = activated.get(1).map(|s| format!("{:?}", s.strategy).to_lowercase());
    let runner_up_score = activated.get(1).map(|s| s.score);

    let risk_score = decision_view.scores.risk;
    let anomaly = decision_view.scores.anomaly;
    let eq = execution_quality.cloned().unwrap_or(crate::pnl::ExecutionQuality {
        price_improvement_bps: None,
        realized_slippage_bps: None,
        liquidity_utilization_ratio: None,
        venue_concentration_hhi: None,
        gas_to_gross_alpha_ratio: None,
        net_alpha_retention_pct: None,
        capital_efficiency: None,
        peak_capital_at_risk_usd: None,
        gas_competitiveness_percentile: None,
        reason_codes: Vec::new(),
    });

    AnalystApiResponse {
        strategy_breakdown: AnalystStrategyBreakdown {
            primary,
            primary_score,
            runner_up,
            runner_up_score,
            confidence: format!("{:?}", sr.confidence).to_lowercase(),
            composite: sr.composite,
        },
        flow: AnalystFlow {
            components: semantic.execution_graph.component_count,
            transfers: transfers.len(),
            has_cycle: semantic.execution_graph.has_cycle,
            hop_count: semantic.economic_narrative.route.len() as u32,
            conserved: flow.conservation_warnings.is_empty(),
        },
        routing: AnalystRouting {
            hypothesis: if semantic.economic_narrative.route.len() > 1 {
                "swap_via_aggregator".to_string()
            } else {
                "direct".to_string()
            },
            confidence: decision_view.final_decision.confidence,
            multi_venue: semantic.economic_narrative.route.len() > 1,
            venue: "unknown".to_string(),
        },
        economic_model: AnalystEconomicModel {
            capital_source: format!("{:?}", semantic.economic_meta.capital_source).to_lowercase(),
            funding_type: format!("{:?}", semantic.economic_narrative.strategy.funding_strategy)
                .to_lowercase(),
            market_interaction: format!("{:?}", semantic.economic_meta.market_interaction)
                .to_lowercase(),
            liquidity_interaction: format!("{:?}", semantic.economic_meta.liquidity_interaction)
                .to_lowercase(),
            is_closed_cycle: pnl.map(|p| p.is_closed_cycle).unwrap_or(false),
        },
        execution_quality: AnalystExecutionQuality {
            price_improvement_bps: eq.price_improvement_bps,
            realized_slippage_bps: eq.realized_slippage_bps,
            capital_efficiency: eq.capital_efficiency,
            peak_capital_at_risk_usd: eq.peak_capital_at_risk_usd,
            reason_codes: eq.reason_codes,
        },
        risk_model: AnalystRiskModel {
            risk_score,
            anomaly_score: anomaly,
            confidence_penalty_applied: decision_view.scores.confidence_penalty > 0.0,
        },
        short_description: derived
            .map(|d| d.short_description.clone())
            .unwrap_or_else(|| "No analyst description available.".to_string()),
    }
}

pub fn build_evidence_api_response(
    gas: &GasAccounting,
    transfers: &[Transfer],
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    flow: &FlowState,
    pnl: Option<&TransactionPnL>,
    registry: &dyn ProtocolRegistry,
) -> EvidenceApiResponse {
    let registry_output = compute_registry_intent(
        registry,
        transfers,
        flow,
        semantic.initiator,
        primitives,
        semantic,
        pnl,
    );
    let mut categories_hit: Vec<String> = registry_output
        .signals
        .categories_hit
        .iter()
        .map(|c| c.as_str().to_string())
        .collect();
    categories_hit.sort();

    let transfer_items = transfers
        .iter()
        .map(|t| EvidenceTransfer {
            from: addr_hex(&t.from),
            to: addr_hex(&t.to),
            asset: asset_symbol(&t.asset),
            amount: t.amount.to_string(),
            execution_index: t.execution_index,
        })
        .collect();
    let primitive_items = primitives
        .iter()
        .map(|p| EvidencePrimitive {
            kind: format!("{:?}", p.kind).to_lowercase(),
            transfer_refs: p.transfer_refs.iter().map(|r| r.0).collect(),
            involved_address_count: p.involved_addresses.len(),
            involved_assets: p.involved_assets.iter().map(asset_symbol).collect(),
        })
        .collect();

    EvidenceApiResponse {
        transfers: transfer_items,
        primitives: primitive_items,
        execution_graph: EvidenceExecutionGraph {
            component_count: semantic.execution_graph.component_count,
            largest_component_size: semantic.execution_graph.largest_component_size,
            has_cycle: semantic.execution_graph.has_cycle,
        },
        pnl: pnl.map(|p| EvidencePnl {
            net_balance_change_usd: p.net_balance_change_usd,
            realized_pnl_usd: p.realized_pnl_usd,
            execution_pnl_usd: p.execution_pnl_usd,
            unrealized_pnl_usd: p.unrealized_pnl_usd,
            execution_capital_deployed_usd: p.execution_capital_deployed_usd,
            gas_cost_usd: p.gas_cost_usd,
            flash_loan_fees_usd: p.flash_loan_fees_usd,
        }),
        gas: EvidenceGas {
            gas_used: gas.gas_used.to_string(),
            proposer_reward_wei: gas.proposer_reward.to_string(),
            burned_base_fee_wei: gas.burned_base_fee.to_string(),
            gas_usd: pnl.map(|p| p.gas_cost_usd),
        },
        registry_intent: EvidenceRegistryIntent {
            composed_intent: crate::compose_intent_label(
                semantic.semantic_strategy,
                &registry_output.intents,
            ),
            categories_hit,
        },
    }
}

/// [`build_decision_api_response`] with tx identity and pipeline slices read from [`TxAnalysis`].
pub fn build_decision_api_response_from_analysis(
    chain: &str,
    block_timestamp: Option<u64>,
    derived: Option<&DerivedMetrics>,
    decision_view: &TxDecisionView,
    analysis: &TxAnalysis,
    registry: &dyn ProtocolRegistry,
) -> DecisionApiResponse {
    let tx_hash = format!("0x{}", hex::encode(analysis.identity.tx_hash.as_slice()));
    build_decision_api_response(
        &tx_hash,
        chain,
        analysis.identity.block_number,
        block_timestamp.or_else(|| analysis.pnl.as_ref().map(|p| p.block_timestamp)),
        &analysis.outcome,
        &analysis.semantic,
        &analysis.tx_class,
        analysis.pnl.as_ref(),
        derived,
        decision_view,
        registry,
    )
}

/// [`build_analyst_api_response`] using flow / transfers / PnL from [`TxAnalysis`].
pub fn build_analyst_api_response_from_analysis(
    derived: Option<&DerivedMetrics>,
    decision_view: &TxDecisionView,
    execution_quality: Option<&crate::pnl::ExecutionQuality>,
    analysis: &TxAnalysis,
) -> AnalystApiResponse {
    build_analyst_api_response(
        &analysis.semantic,
        &analysis.flow,
        &analysis.transfers,
        analysis.pnl.as_ref(),
        derived,
        decision_view,
        execution_quality,
    )
}

/// [`build_evidence_api_response`] using gas, transfers, primitives, flow, semantic, and PnL from [`TxAnalysis`].
pub fn build_evidence_api_response_from_analysis(
    analysis: &TxAnalysis,
    registry: &dyn ProtocolRegistry,
) -> EvidenceApiResponse {
    build_evidence_api_response(
        &analysis.gas,
        &analysis.transfers,
        &analysis.primitives,
        &analysis.semantic,
        &analysis.flow,
        analysis.pnl.as_ref(),
        registry,
    )
}
