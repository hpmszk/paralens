use crate::engine::{FlowState, Primitive, Transfer};
use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;
use crate::protocol_intelligence::ProtocolIntelligence;
use crate::registry::ProtocolRegistry;
use crate::stratergy_topology::{SystemOperationKind, TransactionClass};
use crate::SemanticClassification;
use crate::TxAnalysis;

use super::alpha::{compute_alpha_strength, compute_followability, compute_timing_edge};
use super::calibration::DecisionCalibrationConfig;
use super::decision_engine::derive_final_decision;
use super::economic_verdict::compute_economic_verdict;
use super::protocol_resolver::resolve_all_roles;
use super::scoring::{compute_scores, semantic_capital_cycle, ScoringInput};
use super::signals::rank_signals;
use super::types::{
    DecisionMode, DecisionViewObservability, ProtocolIdentity, ScoreBand, TxDecisionView,
};

#[allow(clippy::too_many_arguments)]
pub fn build_decision_view(
    tx_class: &TransactionClass,
    semantic: &SemanticClassification,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    _flow: &FlowState,
    _transfers: &[Transfer],
    _primitives: &[Primitive],
    protocol_intel: &ProtocolIntelligence,
    registry: &dyn ProtocolRegistry,
    calibration: &DecisionCalibrationConfig,
) -> TxDecisionView {
    if let TransactionClass::SystemOperation(kind) = tx_class {
        return build_decision_view_system_operation(*kind);
    }

    let intent = semantic.intent;
    let protocol_roles = resolve_all_roles(
        &semantic.counterparty_addresses,
        registry,
        protocol_intel,
        semantic,
    );

    let scoring_input = ScoringInput {
        intent,
        semantic,
        derived,
        pnl,
        protocol_roles: &protocol_roles,
    };
    let scores = compute_scores(&scoring_input);
    let followability = compute_followability(semantic);
    let timing_edge = compute_timing_edge(&protocol_roles);
    let alpha_strength = compute_alpha_strength(scores.raw_opportunity, followability, timing_edge);
    let economic_verdict = compute_economic_verdict(
        semantic_capital_cycle(semantic),
        derived,
        pnl,
        &scores,
        alpha_strength,
        calibration,
    );
    let signals = rank_signals(&scores);
    let capital_deployed_usd = derived.map(|d| d.capital_deployed_usd).unwrap_or(0.0);
    let final_decision = derive_final_decision(
        &scores,
        &economic_verdict,
        &signals,
        semantic.intent_confidence,
        alpha_strength,
        capital_deployed_usd,
        calibration,
    );

    let observability = build_observability(
        &scores,
        &economic_verdict,
        derived,
        pnl,
        &protocol_roles,
        calibration,
        final_decision.confidence,
    );

    TxDecisionView {
        intent,
        protocol_roles,
        scores,
        alpha_strength,
        economic_verdict,
        signals,
        final_decision,
        observability,
    }
}

/// [`build_decision_view`] over a Phase-5 [`TxAnalysis`] bundle.
///
/// Flow / transfers / primitives are not used by the decision path today; callers may omit them
/// from the bundle until `TxAnalysis` grows those fields.
pub fn build_decision_view_from_analysis(
    analysis: &TxAnalysis,
    derived: Option<&DerivedMetrics>,
    protocol_intel: &ProtocolIntelligence,
    registry: &dyn ProtocolRegistry,
    calibration: &DecisionCalibrationConfig,
) -> TxDecisionView {
    let empty_flow = FlowState {
        per_address_asset: Default::default(),
        flow_hash: [0u8; 32],
        conservation_warnings: Vec::new(),
    };
    build_decision_view(
        &analysis.tx_class,
        &analysis.semantic,
        derived,
        analysis.pnl.as_ref(),
        &empty_flow,
        &[],
        &[],
        protocol_intel,
        registry,
        calibration,
    )
}

fn system_operation_reason(kind: SystemOperationKind) -> String {
    match kind {
        SystemOperationKind::ContractCreation => {
            "System operation (contract creation); no economic activity.".to_string()
        }
        SystemOperationKind::EmptyCall => {
            "System operation (empty call); no economic activity.".to_string()
        }
        SystemOperationKind::ContractCall => {
            "System operation (contract call); no economic activity.".to_string()
        }
        SystemOperationKind::GovernanceCall => {
            "System operation (governance call); no economic activity.".to_string()
        }
        SystemOperationKind::MetadataUpdate => {
            "System operation (metadata update); no economic activity.".to_string()
        }
        SystemOperationKind::CodeExecution => {
            "System operation (code execution); no economic activity.".to_string()
        }
        SystemOperationKind::UnknownSystemEvent => {
            "System operation; no economic activity.".to_string()
        }
    }
}

fn build_decision_view_system_operation(kind: SystemOperationKind) -> TxDecisionView {
    use super::types::{
        ActionType, CanonicalIntent, DecisionMode, DecisionSignal, EconomicVerdict, FinalDecision,
        RankedSignals, ScoreBand, SignalKind, TxScores,
    };

    let scores = TxScores {
        risk: 0.0,
        raw_opportunity: 0.0,
        adjusted_opportunity: 0.0,
        anomaly: 0.0,
        confidence_penalty: 0.0,
        degraded_reasons: Vec::new(),
    };
    let economic_verdict = EconomicVerdict {
        has_edge: false,
        edge_class: super::types::EdgeClass::None,
        failure_mode: super::types::FailureMode::None,
        verdict_confidence: 1.0,
        evidence: Vec::new(),
    };
    let signals = RankedSignals {
        primary: DecisionSignal {
            kind: SignalKind::Context,
            title: "No signal".to_string(),
            description: String::new(),
            strength: 0.0,
        },
        secondary: Vec::new(),
    };
    let reasoning = system_operation_reason(kind);
    let final_decision = FinalDecision {
        action: ActionType::Ignore,
        confidence: 1.0,
        priority: 18,
        reasoning: reasoning.clone(),
    };

    TxDecisionView {
        intent: CanonicalIntent::Unknown,
        protocol_roles: Vec::new(),
        scores,
        alpha_strength: 0.0,
        economic_verdict,
        signals,
        final_decision,
        observability: DecisionViewObservability {
            mode: DecisionMode::SemanticOnly,
            missing_inputs: Vec::new(),
            score_band: ScoreBand::Low,
            confidence_cap_applied: false,
            confidence_cap_reason: None,
            no_edge_frequency_counter: 0,
            confidence_cap_hit_counter: 0,
            rollback_recommended: false,
        },
    }
}

fn build_observability(
    scores: &super::types::TxScores,
    verdict: &super::types::EconomicVerdict,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    protocol_roles: &[super::types::ProtocolRoleEntry],
    calibration: &DecisionCalibrationConfig,
    final_confidence: f64,
) -> DecisionViewObservability {
    let mut missing_inputs = Vec::new();
    if derived.is_none() {
        missing_inputs.push("derived_metrics".to_string());
    }
    if pnl.is_none() {
        missing_inputs.push("pnl".to_string());
    }
    if protocol_roles.is_empty() {
        missing_inputs.push("protocol_roles".to_string());
    } else if protocol_roles
        .iter()
        .all(|entry| entry.identity == ProtocolIdentity::Unknown)
    {
        missing_inputs.push("protocol_identity_unresolved".to_string());
    } else if protocol_roles
        .iter()
        .any(|entry| entry.confidence < calibration.low_confidence_role_threshold)
    {
        missing_inputs.push("low_confidence_protocol_roles".to_string());
    }

    let mode = if derived.is_some() && pnl.is_some() && missing_inputs.is_empty() {
        DecisionMode::FullContext
    } else if derived.is_none() && pnl.is_none() {
        DecisionMode::SemanticOnly
    } else {
        DecisionMode::PartialContext
    };

    let score_band = if scores.adjusted_opportunity >= 0.70 {
        ScoreBand::High
    } else if scores.adjusted_opportunity >= 0.40 {
        ScoreBand::Medium
    } else {
        ScoreBand::Low
    };
    let cap = if scores.degraded_reasons.len() >= 3 {
        calibration.confidence_cap_sparse
    } else if !scores.degraded_reasons.is_empty() {
        calibration.confidence_cap_partial
    } else {
        1.0
    };
    let confidence_cap_applied = final_confidence >= cap - 1e-9 && cap < 1.0;
    let confidence_cap_reason = if confidence_cap_applied {
        Some(format!("confidence_capped_at_{cap:.2}"))
    } else {
        None
    };

    DecisionViewObservability {
        mode,
        missing_inputs,
        score_band,
        confidence_cap_applied,
        confidence_cap_reason,
        no_edge_frequency_counter: if verdict.has_edge { 0 } else { 1 },
        confidence_cap_hit_counter: if confidence_cap_applied { 1 } else { 0 },
        rollback_recommended: scores.risk >= calibration.rollback_risk_alert_rate
            || (confidence_cap_applied && verdict.has_edge),
    }
}
