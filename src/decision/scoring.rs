use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;
use crate::SemanticClassification;
use crate::SemanticStrategy;

use super::alpha::{apply_opportunity_adjustment, compute_followability, compute_timing_edge};
use super::types::{ProtocolIdentity, ProtocolRoleEntry, TxScores};
use crate::Intent;

pub struct ScoringInput<'a> {
    pub intent: Intent,
    pub semantic: &'a SemanticClassification,
    pub derived: Option<&'a DerivedMetrics>,
    pub pnl: Option<&'a TransactionPnL>,
    pub protocol_roles: &'a [ProtocolRoleEntry],
}

/// Same shape as the old `capital_cycle` branch in `flow_classifier`.
#[inline]
pub fn semantic_capital_cycle(semantic: &SemanticClassification) -> bool {
    semantic.economic_summary.capital_cycle
}

/// Composite flow: long route or SCORE v2 composite activation.
#[inline]
pub fn semantic_composite_flow(semantic: &SemanticClassification) -> bool {
    semantic.economic_narrative.route.len() >= 3 || semantic.strategy_result.composite
}

/// Position-management bucket formerly from `strategy_classifier` (SCORE strategy + derived hops).
#[inline]
pub fn semantic_position_management_bucket(
    semantic: &SemanticClassification,
    derived: Option<&DerivedMetrics>,
) -> bool {
    if let Some(strategy) = semantic.semantic_strategy {
        return !matches!(
            strategy,
            SemanticStrategy::OneSidedOutflow
                | SemanticStrategy::SpotTrade
                | SemanticStrategy::Wrap
                | SemanticStrategy::Unwrap
        );
    }
    if let Some(metrics) = derived {
        if metrics.composite || metrics.hop_count >= 3 {
            return true;
        }
    }
    false
}

pub fn compute_scores(input: &ScoringInput<'_>) -> TxScores {
    let mut degraded_reasons = Vec::new();
    if input.derived.is_none() {
        degraded_reasons.push("missing_derived_metrics".to_string());
    }
    if input.pnl.is_none() {
        degraded_reasons.push("missing_pnl".to_string());
    }
    if input.protocol_roles.is_empty() {
        degraded_reasons.push("missing_protocol_roles".to_string());
    } else if input
        .protocol_roles
        .iter()
        .all(|entry| entry.identity == ProtocolIdentity::Unknown)
    {
        degraded_reasons.push("unknown_protocol_identities".to_string());
    }
    if input
        .protocol_roles
        .iter()
        .any(|entry| entry.confidence < 0.5 && entry.identity != ProtocolIdentity::Known)
    {
        degraded_reasons.push("low_confidence_protocol_roles".to_string());
    }
    if input.semantic.state_score_agreement == crate::LabelAgreement::Conflict {
        degraded_reasons.push("state_score_conflict".to_string());
    }
    if input.semantic.economic_state_confidence < 0.5 {
        degraded_reasons.push("low_economic_state_confidence".to_string());
    }

    let confidence_penalty = (degraded_reasons.len() as f64 * 0.08).clamp(0.0, 0.35);

    let risk_base = score_risk(input);
    let raw_opportunity = score_raw_opportunity(input);
    let anomaly_base = score_anomaly(input);

    let followability = compute_followability(input.semantic);
    let timing_edge = compute_timing_edge(input.protocol_roles);
    let adjusted_opportunity = apply_opportunity_adjustment(raw_opportunity, followability, timing_edge);

    TxScores {
        risk: (risk_base - confidence_penalty).clamp(0.0, 1.0),
        raw_opportunity,
        adjusted_opportunity: (adjusted_opportunity - confidence_penalty).clamp(0.0, 1.0),
        anomaly: (anomaly_base + confidence_penalty).clamp(0.0, 1.0),
        confidence_penalty,
        degraded_reasons,
    }
}

fn score_risk(input: &ScoringInput<'_>) -> f64 {
    let mut risk = 0.2;
    if input.semantic.strategy_result.ambiguous {
        risk += 0.2;
    }
    if input.semantic.state_score_agreement == crate::LabelAgreement::Conflict {
        risk += 0.15;
    }
    if matches!(input.intent, Intent::Borrow | Intent::ManagePosition) {
        risk += 0.15;
    }
    if let Some(pnl) = input.pnl {
        if pnl.strategy_net_after_costs_usd < -1000.0 {
            risk += 0.15;
        }
        if pnl.contains_new_debt {
            risk += 0.1;
        }
    } else {
        risk += 0.1;
    }
    sigmoid(risk, 6.0)
}

fn score_raw_opportunity(input: &ScoringInput<'_>) -> f64 {
    let mut opportunity = match input.intent {
        Intent::Extract => 0.70,
        Intent::Swap => 0.45,
        Intent::ProvideLiquidity | Intent::WithdrawLiquidity => 0.40,
        _ => 0.25,
    };
    if semantic_position_management_bucket(input.semantic, input.derived) {
        opportunity += 0.1;
    }
    if semantic_capital_cycle(input.semantic) {
        opportunity += 0.1;
    }
    if let Some(derived) = input.derived {
        if derived.capital_deployed_usd >= 100_000.0 {
            opportunity += 0.12;
        } else if derived.capital_deployed_usd >= 10_000.0 {
            opportunity += 0.06;
        }
    }
    sigmoid(opportunity, 5.0)
}

fn score_anomaly(input: &ScoringInput<'_>) -> f64 {
    let mut anomaly = if input.semantic.decision_ambiguous { 0.45 } else { 0.20 };
    if semantic_composite_flow(input.semantic) {
        anomaly += 0.12;
    }
    if input.protocol_roles.iter().all(|role| role.confidence < 0.5) {
        anomaly += 0.15;
    }
    sigmoid(anomaly, 5.0)
}

fn sigmoid(value: f64, steepness: f64) -> f64 {
    let centered = value - 0.5;
    1.0 / (1.0 + (-steepness * centered).exp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CapitalModel, CapitalSourceKind, ClassificationConfidence, CompositeComplexity,
        DebtLifecycle, EconomicMeta, EconomicNarrative, EconomicSummary, ExecutionGraphMetadata,
        FundingStrategy, Intent, LiquidityInteraction, MarketInteraction, NarrativeSupplyEffect,
        PrimitiveKind, StrategyClassification, StrategyDimensions, StrategyResult, StructuralRegime,
        SupplyEffect, TopologyKind,
    };
    use alloy_primitives::Address;

    fn dummy_semantic() -> SemanticClassification {
        SemanticClassification {
            primitive: PrimitiveKind::SingleAssetOutflow,
            initiator: Address::ZERO,
            effective_initiator: Address::ZERO,
            user_boundary_address: Address::ZERO,
            user_boundary_confidence: 1.0,
            user_boundary_derivation: crate::semantic::UserBoundaryDerivationKind::SignerIsActor,
            semantic_strategy: None,
            structural_profile: StrategyClassification {
                topology: TopologyKind::PureTransfer,
                outcome: crate::OutcomeKind::Neutral,
                supply: SupplyEffect::None,
                regime: StructuralRegime::TransferOnly,
            },
            execution_graph: ExecutionGraphMetadata {
                component_count: 1,
                largest_component_size: 1,
                has_cycle: false,
                relay_like_addresses: vec![],
            },
            strategy_result: StrategyResult {
                label: None,
                primary: None,
                activated: vec![],
                all_scores: vec![],
                evidence_breakdown: vec![],
                composite: false,
                composite_complexity: CompositeComplexity::None,
                hybrid: false,
                ambiguous: false,
                confidence: ClassificationConfidence::High,
                ambiguity_reasons: vec![],
            },
            decision_confidence: ClassificationConfidence::High,
            decision_ambiguous: false,
            decision_ambiguity_reasons: vec![],
            economic_meta: EconomicMeta {
                capital_source: CapitalSourceKind::Own,
                debt_lifecycle: DebtLifecycle::None,
                market_interaction: MarketInteraction::None,
                liquidity_interaction: LiquidityInteraction::None,
            },
            counterparty_addresses: vec![],
            economic_summary: EconomicSummary::default(),
            economic_narrative: EconomicNarrative {
                strategy: StrategyDimensions {
                    funding_strategy: FundingStrategy::None,
                    capital_model: CapitalModel {
                        borrowed_capital: false,
                        external_capital_required: false,
                        atomic_closure: false,
                    },
                    supply_effect: NarrativeSupplyEffect::None,
                },
                route: vec![],
                profit: vec![],
                liquidation_shaped: false,
            },
            block_miner: None,
            intent: Intent::Transfer,
            intent_confidence: 0.7,
            label_source: crate::LabelSource::Scorer,
            state_score_agreement: crate::LabelAgreement::Neither,
            economic_state_strategy: None,
            scorer_strategy: None,
            economic_state_confidence: 0.0,
            arbitration_reason_codes: vec![],
            tx_roles: crate::TransactionRoles::fallback(Address::ZERO),
        }
    }

    #[test]
    fn scoring_contract_keeps_raw_and_adjusted_distinct() {
        let semantic = dummy_semantic();
        let input = ScoringInput {
            intent: Intent::Swap,
            semantic: &semantic,
            derived: None,
            pnl: None,
            protocol_roles: &[],
        };
        let scores = compute_scores(&input);
        assert!(scores.raw_opportunity >= 0.0 && scores.raw_opportunity <= 1.0);
        assert!(scores.adjusted_opportunity >= 0.0 && scores.adjusted_opportunity <= 1.0);
        assert!(scores.adjusted_opportunity != scores.raw_opportunity);
    }

    #[test]
    fn scoring_marks_missing_inputs_as_degraded() {
        let semantic = dummy_semantic();
        let input = ScoringInput {
            intent: Intent::Transfer,
            semantic: &semantic,
            derived: None,
            pnl: None,
            protocol_roles: &[],
        };
        let scores = compute_scores(&input);
        assert!(scores.confidence_penalty > 0.0);
        assert!(scores
            .degraded_reasons
            .iter()
            .any(|reason| reason == "missing_derived_metrics"));
        assert!(scores
            .degraded_reasons
            .iter()
            .any(|reason| reason == "missing_pnl"));
    }
}
