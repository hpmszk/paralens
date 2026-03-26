//! SCORE v2 — Scorer framework: trait, aggregation, dominance, composite detection.
//!
//! All 14 strategy scorers implement `StrategyScorer`. `score_all` runs every scorer,
//! computes activation strength, selects primary via dominance rule, and detects composites.

use super::signals::ScoringContext;
use super::types::SemanticStrategy;
use crate::stratergy_topology::StructuralRegime;

/// Signal classification tier per SCORE v2 Section 3.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignalTier {
    Defining,
    Structural,
    Separating,
    Corroborating,
    Supporting,
    Penalty,
}

/// Result of evaluating one signal within a scorer.
#[derive(Clone, Debug)]
pub struct SignalResult {
    pub name: &'static str,
    pub tier: SignalTier,
    pub points: i32,
    pub fired: bool,
}

impl SignalResult {
    pub fn contribution(&self) -> i32 {
        if self.fired {
            self.points
        } else {
            0
        }
    }
}

/// Scorer configuration: threshold and tiebreak rank.
#[derive(Clone, Copy, Debug)]
pub struct ScorerConfig {
    pub threshold: u32,
    pub tiebreak_rank: u8,
}

/// Score produced by one strategy scorer for one transaction.
#[derive(Clone, Debug)]
pub struct StrategyScore {
    pub strategy: SemanticStrategy,
    pub score: i32,
    pub threshold: u32,
    pub activation_strength: i32,
    pub eligible: bool,
    pub tiebreak_rank: u8,
    pub gate_decision: GateDecision,
    pub signal_details: Vec<SignalResult>,
}

/// Scorer gate result for auditability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GateDecision {
    Allowed,
    Blocked(&'static str),
}

/// One activated strategy with its score and dominance strength.
#[derive(Clone, Debug)]
pub struct ActivatedStrategy {
    pub strategy: SemanticStrategy,
    pub score: i32,
    pub activation_strength: i32,
}

/// Composite transaction complexity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompositeComplexity {
    None,
    Moderate,
    High,
}

/// Full result of scoring a transaction against all strategies.
#[derive(Clone, Debug)]
pub struct StrategyResult {
    pub label: Option<SemanticStrategy>,
    pub primary: Option<ActivatedStrategy>,
    pub activated: Vec<ActivatedStrategy>,
    pub all_scores: Vec<StrategyScore>,
    pub evidence_breakdown: Vec<StrategyEvidenceBreakdown>,
    pub composite: bool,
    pub composite_complexity: CompositeComplexity,
    pub hybrid: bool,
    pub ambiguous: bool,
    pub confidence: ClassificationConfidence,
    pub ambiguity_reasons: Vec<&'static str>,
}

/// Explainability payload per strategy for downstream analytics/UI.
#[derive(Clone, Debug)]
pub struct StrategyEvidenceBreakdown {
    pub strategy: SemanticStrategy,
    pub score: i32,
    pub threshold: u32,
    pub activation_strength: i32,
    pub gate_decision: GateDecision,
    pub signal_details: Vec<SignalResult>,
}

/// Confidence tier for the final strategy decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClassificationConfidence {
    High,
    Medium,
    Low,
}

/// Trait that every strategy scorer implements.
pub trait StrategyScorer: Sync {
    fn strategy(&self) -> SemanticStrategy;
    fn config(&self) -> ScorerConfig;
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult>;
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[]
    }
    fn gate_reason(&self) -> &'static str {
        "blocked_by_structural_regime"
    }
    fn semantic_gate(&self, _ctx: &ScoringContext) -> GateDecision {
        GateDecision::Allowed
    }

    fn score(&self, ctx: &ScoringContext) -> StrategyScore {
        let allowed = self.allowed_regimes();
        if !allowed.is_empty() && !allowed.contains(&ctx.structural_regime) {
            let cfg = self.config();
            return StrategyScore {
                strategy: self.strategy(),
                score: 0,
                threshold: cfg.threshold,
                activation_strength: -(cfg.threshold as i32),
                eligible: false,
                tiebreak_rank: cfg.tiebreak_rank,
                gate_decision: GateDecision::Blocked(self.gate_reason()),
                signal_details: Vec::new(),
            };
        }
        let semantic_gate = self.semantic_gate(ctx);
        if semantic_gate != GateDecision::Allowed {
            let cfg = self.config();
            return StrategyScore {
                strategy: self.strategy(),
                score: 0,
                threshold: cfg.threshold,
                activation_strength: -(cfg.threshold as i32),
                eligible: false,
                tiebreak_rank: cfg.tiebreak_rank,
                gate_decision: semantic_gate,
                signal_details: Vec::new(),
            };
        }
        let signals = self.evaluate(ctx);

        let mut structural_total: i32 = 0;
        let mut corroborating_total: i32 = 0;
        let mut supporting_total: i32 = 0;
        let mut raw_score: i32 = 0;

        for s in &signals {
            let contrib = s.contribution();
            if contrib <= 0 {
                raw_score += contrib;
                continue;
            }
            match s.tier {
                SignalTier::Structural => {
                    let capped = contrib.min((35 - structural_total).max(0));
                    structural_total += capped;
                    raw_score += capped;
                }
                SignalTier::Corroborating => {
                    let capped = contrib.min((30 - corroborating_total).max(0));
                    corroborating_total += capped;
                    raw_score += capped;
                }
                SignalTier::Supporting => {
                    let capped = contrib.min((18 - supporting_total).max(0));
                    supporting_total += capped;
                    raw_score += capped;
                }
                _ => {
                    raw_score += contrib;
                }
            }
        }

        let score = raw_score.max(0);
        let cfg = self.config();
        let activation_strength = score - cfg.threshold as i32;
        StrategyScore {
            strategy: self.strategy(),
            score,
            threshold: cfg.threshold,
            activation_strength,
            eligible: score >= cfg.threshold as i32,
            tiebreak_rank: cfg.tiebreak_rank,
            gate_decision: GateDecision::Allowed,
            signal_details: signals,
        }
    }
}

/// Run all 14 scorers on a transaction and produce the full result.
pub fn score_all(ctx: &ScoringContext) -> StrategyResult {
    let all_scores: Vec<StrategyScore> = super::scorers::ALL_SCORERS
        .iter()
        .map(|s| s.score(ctx))
        .collect();

    let activated: Vec<ActivatedStrategy> = all_scores
        .iter()
        .filter(|s| s.eligible)
        .map(|s| ActivatedStrategy {
            strategy: s.strategy,
            score: s.score,
            activation_strength: s.activation_strength,
        })
        .collect();

    let ranked_primary = activated
        .iter()
        .max_by(|a, b| {
            a.activation_strength
                .cmp(&b.activation_strength)
                .then_with(|| {
                    let rank_a = all_scores
                        .iter()
                        .find(|s| s.strategy == a.strategy)
                        .map(|s| s.tiebreak_rank)
                        .unwrap_or(u8::MAX);
                    let rank_b = all_scores
                        .iter()
                        .find(|s| s.strategy == b.strategy)
                        .map(|s| s.tiebreak_rank)
                        .unwrap_or(u8::MAX);
                    rank_b.cmp(&rank_a)
                })
        })
        .cloned();

    let composite = activated.len() >= 2;
    let composite_complexity = match activated.len() {
        0 | 1 => CompositeComplexity::None,
        2 => CompositeComplexity::Moderate,
        _ => CompositeComplexity::High,
    };

    let mut ambiguity_reasons = Vec::new();
    let mut sorted_activated = activated.clone();
    sorted_activated.sort_by(|a, b| {
        b.activation_strength
            .cmp(&a.activation_strength)
            .then_with(|| {
                let rank_a = all_scores
                    .iter()
                    .find(|s| s.strategy == a.strategy)
                    .map(|s| s.tiebreak_rank)
                    .unwrap_or(u8::MAX);
                let rank_b = all_scores
                    .iter()
                    .find(|s| s.strategy == b.strategy)
                    .map(|s| s.tiebreak_rank)
                    .unwrap_or(u8::MAX);
                rank_a.cmp(&rank_b)
            })
    });

    let margin = match (sorted_activated.first(), sorted_activated.get(1)) {
        (Some(p), Some(r)) => Some(p.activation_strength - r.activation_strength),
        (Some(p), None) => Some(p.activation_strength),
        _ => None,
    };
    let ambiguity_epsilon = if super::signals::liquidation_protocol_confirmed(ctx) {
        4
    } else {
        8
    };
    if let Some(m) = margin {
        if sorted_activated.len() >= 2 && m <= ambiguity_epsilon {
            ambiguity_reasons.push("low_margin_competition");
        }
        if sorted_activated.len() == 1 && m <= 3 {
            ambiguity_reasons.push("weak_single_activation");
        }
    }
    if ranked_primary
        .as_ref()
        .map(|p| p.strategy == SemanticStrategy::Liquidation)
        .unwrap_or(false)
        && !super::signals::liquidation_protocol_confirmed(ctx)
    {
        ambiguity_reasons.push("liquidation_without_protocol_confirmation");
    }
    if ranked_primary
        .as_ref()
        .map(|p| p.strategy == SemanticStrategy::FlashLoanLiquidation)
        .unwrap_or(false)
        && !super::signals::liquidation_protocol_confirmed(ctx)
    {
        ambiguity_reasons.push("flash_liquidation_without_protocol_confirmation");
    }
    if super::signals::contradictory_liquidation_redeem_evidence(ctx) {
        ambiguity_reasons.push("contradictory_liquidation_redeem_evidence");
    }
    let ambiguous = !ambiguity_reasons.is_empty();
    let hybrid =
        sorted_activated.len() >= 2 && margin.map(|m| m <= ambiguity_epsilon).unwrap_or(false);
    let confidence = if ambiguous {
        ClassificationConfidence::Low
    } else {
        match margin {
            Some(m) if m >= 15 => ClassificationConfidence::High,
            Some(_) => ClassificationConfidence::Medium,
            None => ClassificationConfidence::Low,
        }
    };
    let primary = if ambiguous { None } else { ranked_primary };
    let label = primary.as_ref().map(|a| a.strategy);
    let evidence_breakdown = all_scores
        .iter()
        .map(|s| StrategyEvidenceBreakdown {
            strategy: s.strategy,
            score: s.score,
            threshold: s.threshold,
            activation_strength: s.activation_strength,
            gate_decision: s.gate_decision,
            signal_details: s.signal_details.clone(),
        })
        .collect();

    StrategyResult {
        label,
        primary,
        activated,
        all_scores,
        evidence_breakdown,
        composite,
        composite_complexity,
        hybrid,
        ambiguous,
        confidence,
        ambiguity_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};
    use alloy_primitives::{Address, I256, U256};

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    fn make_flow(entries: Vec<((Address, AssetId), FlowEntry)>) -> FlowState {
        FlowState {
            per_address_asset: entries.into_iter().collect(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        }
    }

    #[test]
    fn structural_cap_limits_stacking() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        // Two exchanges forming a cycle — ArbitrageScorer will fire both
        // has_multi_exchange (26 Structural) and route_forms_cycle (24 Structural) = 50
        // but structural cap is 35, so effective = 35.
        let flow = make_flow(vec![
            ((user, eth), FlowEntry { gross_in: U256::from(110u64), gross_out: U256::from(100u64), net: I256::from_raw(U256::from(10u64)) }),
            ((pool1, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(110u64), net: -I256::from_raw(U256::from(110u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let ctx = crate::semantic::signals::ScoringContext::new(
            &flow,
            &prims,
            &[],
            user,
            crate::stratergy_topology::StructuralRegime::ExchangeOnly,
        );

        let arb_score = crate::semantic::scorers::ArbitrageScorer.score(&ctx);
        // has_multi_exchange (26) + route_forms_cycle (24) would be 50 uncapped.
        // With structural cap at 35: only 35 points from structural.
        // Defining: capital_source_own = 28 (own capital, no round-trip)
        // Corroborating: initiator_net_positive = 22
        // Expected total = 28 + 35 + 22 = 85
        let structural_total: i32 = arb_score
            .signal_details
            .iter()
            .filter(|s| s.tier == SignalTier::Structural && s.fired)
            .map(|s| s.points)
            .sum();
        assert_eq!(structural_total, 50, "raw structural should be 50");
        assert!(arb_score.score <= 28 + 35 + 22, "capped score should not exceed 85");
        assert!(arb_score.score < 28 + 50 + 22, "score should be less than uncapped 100");
    }
}
