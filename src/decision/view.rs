use crate::engine::{FlowState, Primitive, Transfer};
use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;
use crate::protocol_intelligence::ProtocolIntelligence;
use crate::registry::ProtocolRegistry;
use crate::registry_intent::compute_registry_intent;
use crate::SemanticClassification;

use super::alpha::{compute_alpha_strength, compute_followability, compute_timing_edge};
use super::calibration::DecisionCalibrationConfig;
use super::decision_engine::derive_final_decision;
use super::economic_verdict::compute_economic_verdict;
use super::flow_classifier::classify_flow;
use super::intent_resolver::resolve_intent;
use super::protocol_resolver::resolve_all_roles;
use super::scoring::{compute_scores, ScoringInput};
use super::signals::rank_signals;
use super::strategy_classifier::classify_strategy;
use super::types::{
    DecisionMode, DecisionViewObservability, ProtocolIdentity, ScoreBand, TxDecisionView,
};
use super::wallet_heuristics::classify_persona;

#[allow(clippy::too_many_arguments)]
pub fn build_decision_view(
    semantic: &SemanticClassification,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    flow: &FlowState,
    transfers: &[Transfer],
    primitives: &[Primitive],
    protocol_intel: &ProtocolIntelligence,
    registry: &dyn ProtocolRegistry,
    calibration: &DecisionCalibrationConfig,
) -> TxDecisionView {
    let registry_output = compute_registry_intent(
        registry,
        transfers,
        flow,
        semantic.initiator,
        primitives,
        semantic,
        pnl,
    );
    let registry_signals = Some(&registry_output.signals);

    let (intent, _intent_confidence) = resolve_intent(semantic, registry_signals);
    let flow_pattern = classify_flow(semantic);
    let strategy_class = classify_strategy(semantic, derived);
    let protocol_roles = resolve_all_roles(
        &semantic.counterparty_addresses,
        registry,
        protocol_intel,
        semantic,
    );
    let persona = classify_persona(semantic, derived, pnl, protocol_intel, &protocol_roles);

    let scoring_input = ScoringInput {
        intent,
        flow_pattern,
        strategy_class,
        persona: &persona,
        semantic,
        derived,
        pnl,
        protocol_roles: &protocol_roles,
    };
    let scores = compute_scores(&scoring_input);
    let followability = compute_followability(&persona);
    let timing_edge = compute_timing_edge(&protocol_roles);
    let alpha_strength = compute_alpha_strength(scores.raw_opportunity, followability, timing_edge);
    let economic_verdict = compute_economic_verdict(
        flow_pattern,
        derived,
        pnl,
        &scores,
        alpha_strength,
        calibration,
    );
    let signals = rank_signals(&scoring_input, &scores);
    let capital_deployed_usd = derived.map(|d| d.capital_deployed_usd).unwrap_or(0.0);
    let final_decision = derive_final_decision(
        &scores,
        &economic_verdict,
        &signals,
        &persona,
        alpha_strength,
        intent,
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
        flow_pattern,
        strategy_class,
        persona,
        protocol_roles,
        scores,
        alpha_strength,
        economic_verdict,
        signals,
        final_decision,
        observability,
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
