//! SCORE v2 — Scorer framework: trait, aggregation, dominance, composite detection.
//!
//! All 14 strategy scorers implement `StrategyScorer`. `score_all` runs every scorer,
//! computes activation strength, selects primary via dominance rule, and detects composites.

use super::signals::ScoringContext;
use super::types::SemanticStrategy;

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
        if self.fired { self.points } else { 0 }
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
    pub signal_details: Vec<SignalResult>,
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
    pub primary: Option<ActivatedStrategy>,
    pub activated: Vec<ActivatedStrategy>,
    pub all_scores: Vec<StrategyScore>,
    pub composite: bool,
    pub composite_complexity: CompositeComplexity,
}

/// Trait that every strategy scorer implements.
pub trait StrategyScorer {
    fn strategy(&self) -> SemanticStrategy;
    fn config(&self) -> ScorerConfig;
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult>;

    fn score(&self, ctx: &ScoringContext) -> StrategyScore {
        let signals = self.evaluate(ctx);
        let raw_score: i32 = signals.iter().map(|s| s.contribution()).sum();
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
            signal_details: signals,
        }
    }
}

/// Run all 14 scorers on a transaction and produce the full result.
pub fn score_all(ctx: &ScoringContext) -> StrategyResult {
    let scorers = super::scorers::all_scorers();
    let all_scores: Vec<StrategyScore> = scorers.iter().map(|s| s.score(ctx)).collect();

    let activated: Vec<ActivatedStrategy> = all_scores
        .iter()
        .filter(|s| s.eligible)
        .map(|s| ActivatedStrategy {
            strategy: s.strategy,
            score: s.score,
            activation_strength: s.activation_strength,
        })
        .collect();

    let primary = activated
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

    StrategyResult {
        primary,
        activated,
        all_scores,
        composite,
        composite_complexity,
    }
}
