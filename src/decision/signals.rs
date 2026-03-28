use super::scoring::ScoringInput;
use super::types::{DecisionSignal, RankedSignals, SignalKind, TxScores};

pub fn rank_signals(input: &ScoringInput<'_>, scores: &TxScores) -> RankedSignals {
    let mut candidates = Vec::new();

    candidates.push(DecisionSignal {
        kind: SignalKind::Risk,
        title: "Risk Profile".to_string(),
        description: format!("Composite risk score {:.2}", scores.risk),
        strength: scores.risk,
    });
    candidates.push(DecisionSignal {
        kind: SignalKind::Opportunity,
        title: "Opportunity".to_string(),
        description: format!(
            "Adjusted opportunity {:.2} (raw {:.2})",
            scores.adjusted_opportunity, scores.raw_opportunity
        ),
        strength: scores.adjusted_opportunity,
    });
    candidates.push(DecisionSignal {
        kind: SignalKind::Anomaly,
        title: "Anomaly".to_string(),
        description: format!("Anomaly score {:.2}", scores.anomaly),
        strength: scores.anomaly,
    });

    if input.persona.degraded_mode {
        candidates.push(DecisionSignal {
            kind: SignalKind::Context,
            title: "Degraded Context".to_string(),
            description: format!(
                "Missing context: {}",
                input.persona.degraded_reasons.join(", ")
            ),
            strength: 0.5,
        });
    }

    candidates.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    let primary = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| DecisionSignal {
            kind: SignalKind::Context,
            title: "No Signal".to_string(),
            description: "No meaningful signals produced".to_string(),
            strength: 0.0,
        });
    let secondary = candidates.into_iter().skip(1).take(2).collect();
    RankedSignals { primary, secondary }
}
