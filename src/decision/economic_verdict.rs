use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;

use super::calibration::DecisionCalibrationConfig;
use super::types::{EconomicVerdict, EdgeClass, FailureMode, TxScores};

pub fn compute_economic_verdict(
    capital_cycle: bool,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    scores: &TxScores,
    alpha_strength: f64,
    semantic: &crate::SemanticClassification,
    calibration: &DecisionCalibrationConfig,
) -> EconomicVerdict {
    let mut evidence = Vec::new();
    let mut failure_mode = FailureMode::None;

    // Edge signal: prefer L7 atomic profit; otherwise suppress positive swap residuals but keep losses.
    // When PnL is missing, fall back to derived `net_after_all_costs_usd`.
    let net_after_costs = pnl
        .map(|p| match p.atomic_profit_usd {
            Some(a) => a,
            None => p.strategy_net_after_costs_usd.min(0.0),
        })
        .unwrap_or_else(|| derived.map(|d| d.net_after_all_costs_usd).unwrap_or(0.0));
    evidence.push(format!("net_after_costs:{net_after_costs:.4}"));
    evidence.push(format!("alpha_strength:{alpha_strength:.4}"));
    evidence.push(format!(
        "adjusted_opportunity:{:.4}",
        scores.adjusted_opportunity
    ));
    evidence.push(format!(
        "state_confidence:{:.4}",
        semantic.economic_state_confidence
    ));
    evidence.push(format!(
        "state_score_agreement:{:?}",
        semantic.state_score_agreement
    ));

    let valuation_uncertain = pnl
        .map(|p| {
            matches!(p.valuation_confidence.tier, crate::pnl::types::ConfidenceTier::None)
                || p.valuation_confidence.score <= 0.0
                || p.valuation_warnings
                    .iter()
                    .any(|warning| warning.contains("execution_pnl_capped"))
        })
        .unwrap_or(false);
    let valuation_capped = pnl
        .map(|p| {
            p.valuation_warnings
                .iter()
                .any(|warning| warning.contains("execution_pnl_capped"))
        })
        .unwrap_or(false);
    if valuation_capped {
        failure_mode = FailureMode::ValuationUncertain;
        evidence.push("valuation_warning:execution_pnl_capped".to_string());
    }
    if semantic.state_score_agreement == crate::LabelAgreement::Conflict {
        failure_mode = FailureMode::ValuationUncertain;
        evidence.push("arbitration_conflict:state_vs_scorer".to_string());
    }

    let no_edge = capital_cycle
        && net_after_costs <= 0.0
        && alpha_strength < calibration.edge_alpha_min;
    if no_edge {
        if valuation_uncertain {
            failure_mode = FailureMode::ValuationUncertain;
            evidence.push("valuation_uncertain:no_price_basis".to_string());
        } else if net_after_costs < 0.0 {
            failure_mode = FailureMode::GasLoss;
        } else {
            failure_mode = FailureMode::NoAlpha;
        }
        return EconomicVerdict {
            has_edge: false,
            edge_class: EdgeClass::None,
            failure_mode,
            verdict_confidence: if valuation_uncertain { 0.62 } else { 0.86 },
            evidence,
        };
    }

    if net_after_costs <= 0.0 && scores.adjusted_opportunity < calibration.edge_opportunity_min {
        let fallback_failure = if valuation_uncertain {
            FailureMode::ValuationUncertain
        } else if failure_mode == FailureMode::None {
            FailureMode::NoAlpha
        } else {
            failure_mode
        };
        return EconomicVerdict {
            has_edge: false,
            edge_class: EdgeClass::None,
            failure_mode: fallback_failure,
            verdict_confidence: if valuation_uncertain { 0.58 } else { 0.74 },
            evidence,
        };
    }

    let edge_class = if scores.adjusted_opportunity >= 0.80 && alpha_strength >= 0.75 {
        EdgeClass::HighConviction
    } else if scores.adjusted_opportunity >= 0.65 {
        EdgeClass::Copyable
    } else {
        EdgeClass::Weak
    };

    EconomicVerdict {
        has_edge: true,
        edge_class,
        failure_mode,
        verdict_confidence: 0.70,
        evidence,
    }
}
