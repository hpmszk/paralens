use super::calibration::DecisionCalibrationConfig;
use super::types::{ActionType, EconomicVerdict, FinalDecision, RankedSignals, TxScores};

pub fn derive_final_decision(
    scores: &TxScores,
    economic_verdict: &EconomicVerdict,
    signals: &RankedSignals,
    intent_confidence: f64,
    alpha_strength: f64,
    capital_deployed_usd: f64,
    calibration: &DecisionCalibrationConfig,
) -> FinalDecision {
    if !economic_verdict.has_edge
        && economic_verdict.failure_mode != super::types::FailureMode::ValuationUncertain
        && scores.risk < calibration.risk_alert_threshold
        && scores.anomaly < 0.7
    {
        return FinalDecision {
            action: ActionType::Ignore,
            confidence: apply_confidence_bounds(
                0.72 * economic_verdict.verdict_confidence,
                scores,
                calibration,
            ),
            priority: 18,
            reasoning: format!(
                "No economic edge detected ({:?}); deprioritizing despite structural activity.",
                economic_verdict.failure_mode
            ),
        };
    }

    if scores.risk >= calibration.risk_alert_threshold {
        return FinalDecision {
            action: ActionType::RiskAlert,
            confidence: apply_confidence_bounds(
                scores.risk * (1.0 - scores.confidence_penalty),
                scores,
                calibration,
            ),
            priority: 95,
            reasoning: format!(
                "Elevated risk ({:.2}); primary signal {}.",
                scores.risk, signals.primary.title
            ),
        };
    }

    if !economic_verdict.has_edge
        && economic_verdict.failure_mode == super::types::FailureMode::ValuationUncertain
    {
        return FinalDecision {
            action: ActionType::Monitor,
            confidence: apply_confidence_bounds(
                0.52 * (1.0 - scores.confidence_penalty),
                scores,
                calibration,
            ),
            priority: 42,
            reasoning: "Valuation incomplete; monitoring instead of suppressing as NoAlpha."
                .to_string(),
        };
    }

    if economic_verdict.has_edge
        && scores.adjusted_opportunity >= calibration.monitor_opportunity_threshold
        && capital_deployed_usd >= 10_000.0
    {
        return FinalDecision {
            action: ActionType::Monitor,
            confidence: apply_confidence_bounds(
                (0.6 * scores.adjusted_opportunity + 0.25 * alpha_strength + 0.15 * intent_confidence)
                    * (1.0 - scores.confidence_penalty),
                scores,
                calibration,
            ),
            priority: 65,
            reasoning: format!(
                "Potential edge ({:?}): adjusted opportunity {:.2}, alpha {:.2}.",
                economic_verdict.edge_class, scores.adjusted_opportunity, alpha_strength
            ),
        };
    }

    let low_signal = scores.adjusted_opportunity < calibration.ignore_threshold
        && scores.risk < calibration.risk_alert_threshold * 0.7
        && scores.anomaly < 0.55;
    if low_signal {
        return FinalDecision {
            action: ActionType::Ignore,
            confidence: apply_confidence_bounds(
                0.65 * (1.0 - scores.confidence_penalty),
                scores,
                calibration,
            ),
            priority: 20,
            reasoning: "No actionable edge and low signal quality.".to_string(),
        };
    }

    FinalDecision {
        action: ActionType::Monitor,
        confidence: apply_confidence_bounds(
            0.50 * (1.0 - scores.confidence_penalty),
            scores,
            calibration,
        ),
        priority: 45,
        reasoning: format!(
            "Mixed evidence; keep under observation (edge={:?}).",
            economic_verdict.edge_class
        ),
    }
}

fn apply_confidence_bounds(
    raw_confidence: f64,
    scores: &TxScores,
    calibration: &DecisionCalibrationConfig,
) -> f64 {
    let degraded_count = scores.degraded_reasons.len();
    let cap = if degraded_count >= 3 {
        calibration.confidence_cap_sparse
    } else if degraded_count >= 1 {
        calibration.confidence_cap_partial
    } else {
        1.0
    };
    raw_confidence
        .clamp(calibration.confidence_floor_coherent, 1.0)
        .min(cap)
}
