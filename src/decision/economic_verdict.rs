use crate::pnl::derived::DerivedMetrics;
use crate::pnl::types::TransactionPnL;

use super::calibration::DecisionCalibrationConfig;
use super::types::{EconomicVerdict, EdgeClass, FailureMode, FlowPattern, TxScores};

pub fn compute_economic_verdict(
    flow_pattern: FlowPattern,
    derived: Option<&DerivedMetrics>,
    pnl: Option<&TransactionPnL>,
    scores: &TxScores,
    alpha_strength: f64,
    calibration: &DecisionCalibrationConfig,
) -> EconomicVerdict {
    let mut evidence = Vec::new();
    let mut failure_mode = FailureMode::None;

    let net_after_costs = derived
        .map(|d| d.net_after_all_costs_usd)
        .unwrap_or_else(|| pnl.map(|p| p.realized_pnl_usd).unwrap_or(0.0));
    evidence.push(format!("net_after_costs:{net_after_costs:.4}"));
    evidence.push(format!("alpha_strength:{alpha_strength:.4}"));
    evidence.push(format!(
        "adjusted_opportunity:{:.4}",
        scores.adjusted_opportunity
    ));

    let valuation_uncertain = pnl
        .map(|p| {
            p.valuation_warnings
                .iter()
                .any(|warning| warning.contains("execution_pnl_capped"))
        })
        .unwrap_or(false);
    if valuation_uncertain {
        failure_mode = FailureMode::ValuationUncertain;
        evidence.push("valuation_warning:execution_pnl_capped".to_string());
    }

    let no_edge = matches!(flow_pattern, FlowPattern::RoundTrip)
        && net_after_costs <= 0.0
        && alpha_strength < calibration.edge_alpha_min;
    if no_edge {
        if net_after_costs < 0.0 {
            failure_mode = FailureMode::GasLoss;
        } else {
            failure_mode = FailureMode::NoAlpha;
        }
        return EconomicVerdict {
            has_edge: false,
            edge_class: EdgeClass::None,
            failure_mode,
            verdict_confidence: 0.86,
            evidence,
        };
    }

    if net_after_costs <= 0.0 && scores.adjusted_opportunity < calibration.edge_opportunity_min {
        return EconomicVerdict {
            has_edge: false,
            edge_class: EdgeClass::None,
            failure_mode: if failure_mode == FailureMode::None {
                FailureMode::NoAlpha
            } else {
                failure_mode
            },
            verdict_confidence: 0.74,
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
