//! Evidence-style JSON: transfers, primitives, execution graph, optional PnL snapshot, gas, registry intent.

use serde::Serialize;

use crate::engine::{GasAccounting, MovementSource, Primitive, Transfer};
use crate::pnl::types::TransactionPnL;
use crate::registry::ProtocolRegistry;
use crate::registry_intent::compute_registry_intent;
use crate::semantic::{L7Hints, SemanticClassification};
use crate::tx_analysis::EngineOutput;
use crate::TxAnalysis;

use super::fmt::{addr_hex, asset_symbol};

#[derive(Serialize)]
pub struct EvidenceResponse {
    pub transfers: Vec<EvidenceTransfer>,
    pub primitives: Vec<EvidencePrimitive>,
    pub execution_graph: EvidenceExecutionGraph,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnl: Option<EvidencePnl>,
    pub gas: EvidenceGas,
    pub registry_intent: EvidenceRegistryIntent,
    pub semantic_authority: EvidenceSemanticAuthority,
}

#[derive(Serialize)]
pub struct EvidenceTransfer {
    pub from: String,
    pub to: String,
    pub asset: String,
    pub amount: String,
    pub execution_index: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_raw_index: Option<u32>,
    pub movement_source: String,
    pub host_trace_depth: u32,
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
    pub strategy_net_after_costs_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atomic_profit_usd: Option<f64>,
    pub execution_pnl_usd: f64,
    pub unrealized_pnl_usd: f64,
    pub execution_capital_deployed_usd: f64,
    pub is_closed_cycle: bool,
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

#[derive(Serialize)]
pub struct EvidenceSemanticAuthority {
    pub label_source: String,
    pub state_score_agreement: String,
    pub economic_state_confidence: f64,
    pub arbitration_reason_codes: Vec<String>,
}

fn build_inner(
    gas: &GasAccounting,
    transfers: &[Transfer],
    primitives: &[Primitive],
    semantic: &SemanticClassification,
    flow: &crate::engine::FlowState,
    pnl: Option<&TransactionPnL>,
    registry: &dyn ProtocolRegistry,
) -> EvidenceResponse {
    let l7_for_intent = pnl.map(L7Hints::from);
    let registry_output = compute_registry_intent(
        registry,
        transfers,
        flow,
        semantic.initiator,
        primitives,
        semantic,
        l7_for_intent.as_ref(),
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
            log_index: t.log_index,
            trace_raw_index: t.trace_raw_index,
            movement_source: match t.movement_source {
                MovementSource::Trace => "trace".to_string(),
                MovementSource::Log => "log".to_string(),
            },
            host_trace_depth: t.host_trace_depth,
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

    EvidenceResponse {
        transfers: transfer_items,
        primitives: primitive_items,
        execution_graph: EvidenceExecutionGraph {
            component_count: semantic.execution_graph.component_count,
            largest_component_size: semantic.execution_graph.largest_component_size,
            has_cycle: semantic.execution_graph.has_cycle,
        },
        pnl: pnl.map(|p| EvidencePnl {
            net_balance_change_usd: p.net_balance_change_usd,
            strategy_net_after_costs_usd: p.strategy_net_after_costs_usd,
            atomic_profit_usd: p.atomic_profit_usd,
            execution_pnl_usd: p.execution_pnl_usd,
            unrealized_pnl_usd: p.unrealized_pnl_usd,
            execution_capital_deployed_usd: p.execution_capital_deployed_usd,
            is_closed_cycle: p.is_closed_cycle,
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
        semantic_authority: EvidenceSemanticAuthority {
            label_source: match semantic.label_source {
                crate::LabelSource::Scorer => "scorer".to_string(),
                crate::LabelSource::EconomicState => "economic_state".to_string(),
                crate::LabelSource::ScorerFallback => "scorer_fallback".to_string(),
            },
            state_score_agreement: match semantic.state_score_agreement {
                crate::LabelAgreement::Match => "match".to_string(),
                crate::LabelAgreement::Conflict => "conflict".to_string(),
                crate::LabelAgreement::StateOnly => "state_only".to_string(),
                crate::LabelAgreement::ScorerOnly => "scorer_only".to_string(),
                crate::LabelAgreement::Neither => "neither".to_string(),
            },
            economic_state_confidence: semantic.economic_state_confidence,
            arbitration_reason_codes: semantic.arbitration_reason_codes.clone(),
        },
    }
}

/// Pure projection from [`TxAnalysis`] + [`EngineOutput`] + registry.
pub fn serialize_evidence(
    analysis: &TxAnalysis,
    engine: &EngineOutput,
    registry: &dyn ProtocolRegistry,
) -> EvidenceResponse {
    build_inner(
        &analysis.gas,
        &engine.transfers,
        &engine.primitives,
        &analysis.semantic,
        &engine.flow,
        analysis.pnl.as_ref(),
        registry,
    )
}
