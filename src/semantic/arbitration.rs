use crate::semantic::{LabelAgreement, LabelSource, SemanticStrategy};

#[derive(Clone, Debug, PartialEq)]
pub struct ArbitrationInput {
    pub scorer_label: Option<SemanticStrategy>,
    pub state_label: Option<SemanticStrategy>,
    pub state_confidence: f64,
    pub state_authoritative_enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArbitrationResult {
    pub final_label: Option<SemanticStrategy>,
    pub label_source: LabelSource,
    pub agreement: LabelAgreement,
    pub reason_codes: Vec<String>,
}

pub fn arbitrate_label(input: ArbitrationInput) -> ArbitrationResult {
    let agreement = match (input.state_label, input.scorer_label) {
        (Some(a), Some(b)) if a == b => LabelAgreement::Match,
        (Some(_), Some(_)) => LabelAgreement::Conflict,
        (Some(_), None) => LabelAgreement::StateOnly,
        (None, Some(_)) => LabelAgreement::ScorerOnly,
        (None, None) => LabelAgreement::Neither,
    };
    let mut reason_codes = Vec::new();
    let high_state_conf = input.state_confidence >= 0.7;
    let (final_label, label_source) = if !input.state_authoritative_enabled {
        reason_codes.push("state_authority_disabled".to_string());
        (input.scorer_label.or(input.state_label), LabelSource::Scorer)
    } else if high_state_conf {
        if agreement == LabelAgreement::Conflict {
            reason_codes.push("high_conflict_state_overrides_scorer".to_string());
        } else {
            reason_codes.push("high_state_confidence".to_string());
        }
        (
            input.state_label.or(input.scorer_label),
            LabelSource::EconomicState,
        )
    } else {
        reason_codes.push("low_state_confidence_fallback".to_string());
        (
            input.scorer_label.or(input.state_label),
            LabelSource::ScorerFallback,
        )
    };

    ArbitrationResult {
        final_label,
        label_source,
        agreement,
        reason_codes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SemanticStrategy;

    #[test]
    fn high_conflict_prefers_state_when_authoritative() {
        let out = arbitrate_label(ArbitrationInput {
            scorer_label: Some(SemanticStrategy::SpotTrade),
            state_label: Some(SemanticStrategy::Arbitrage),
            state_confidence: 0.9,
            state_authoritative_enabled: true,
        });
        assert_eq!(out.final_label, Some(SemanticStrategy::Arbitrage));
        assert_eq!(out.label_source, LabelSource::EconomicState);
    }
}
