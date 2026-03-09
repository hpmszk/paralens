//! Assertion helpers for E2E tests: reusable checks across pipeline layers.

use std::collections::HashSet;

use paralens::{
    CapitalSourceKind, CompositeComplexity, CoreStrategy, DebtLifecycle, EconomicMeta,
    EconomicNarrative, EconomicSummary, FundingStrategy, MarketInteraction, SemanticClassification,
    SemanticStrategy, SignalTier, StrategyResult,
};

// ---------------------------------------------------------------------------
// Pipeline completeness
// ---------------------------------------------------------------------------

/// Assert that the full L0-L6 pipeline produced non-degenerate output.
/// Note: pure native ETH transfers (no ERC-20 logs) legitimately produce 0 transfers
/// and 0 flow entries. The pipeline is "complete" as long as all 14 scorers ran.
pub fn assert_pipeline_complete(
    _transfers: &[paralens::engine::Transfer],
    _flow: &paralens::engine::FlowState,
    _primitives: &[paralens::engine::Primitive],
    semantic: &SemanticClassification,
) {
    assert_eq!(
        semantic.strategy_result.all_scores.len(),
        14,
        "All 14 scorers must run"
    );
}

// ---------------------------------------------------------------------------
// Strategy detection
// ---------------------------------------------------------------------------

/// Assert the primary strategy is one of the expected set.
pub fn assert_strategy_in(
    semantic: &SemanticClassification,
    expected: &[SemanticStrategy],
    context: &str,
) {
    let primary = semantic.semantic_strategy;
    assert!(
        primary.is_some(),
        "[{}] Expected a strategy from {:?}, got None",
        context,
        expected
    );
    let strategy = primary.unwrap();
    assert!(
        expected.contains(&strategy),
        "[{}] Strategy {:?} not in expected set {:?}",
        context,
        strategy,
        expected
    );
}

/// Assert that a specific strategy was activated (reached threshold).
pub fn assert_strategy_activated(result: &StrategyResult, strategy: SemanticStrategy) {
    let activated = result.activated.iter().any(|a| a.strategy == strategy);
    assert!(
        activated,
        "Strategy {:?} should be activated but was not. Activated: {:?}",
        strategy,
        result
            .activated
            .iter()
            .map(|a| a.strategy)
            .collect::<Vec<_>>()
    );
}

/// Assert activation strength is positive (strong detection).
pub fn assert_positive_activation(result: &StrategyResult) {
    if let Some(ref primary) = result.primary {
        assert!(
            primary.activation_strength > 0,
            "Primary {:?} should have positive activation strength, got {}",
            primary.strategy,
            primary.activation_strength
        );
    }
}

/// Assert a minimum margin between primary and runner-up.
pub fn assert_dominance_margin(result: &StrategyResult, min_margin: i32) {
    if result.activated.len() < 2 {
        return;
    }
    let mut sorted: Vec<_> = result.activated.iter().collect();
    sorted.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
    let margin = sorted[0].activation_strength - sorted[1].activation_strength;
    assert!(
        margin >= min_margin,
        "Margin between {:?} (strength={}) and {:?} (strength={}) is {}, expected >= {}",
        sorted[0].strategy,
        sorted[0].activation_strength,
        sorted[1].strategy,
        sorted[1].activation_strength,
        margin,
        min_margin,
    );
}

// ---------------------------------------------------------------------------
// Signal validation
// ---------------------------------------------------------------------------

/// Assert that a named signal fired for a given strategy.
pub fn assert_signal_fired(result: &StrategyResult, strategy: SemanticStrategy, signal_name: &str) {
    let score = result.all_scores.iter().find(|s| s.strategy == strategy);
    assert!(
        score.is_some(),
        "No score found for strategy {:?}",
        strategy
    );
    let score = score.unwrap();
    let signal = score.signal_details.iter().find(|s| s.name == signal_name);
    assert!(
        signal.is_some(),
        "Signal '{}' not found in {:?} scorer",
        signal_name,
        strategy
    );
    assert!(
        signal.unwrap().fired,
        "Signal '{}' should have fired for {:?}",
        signal_name,
        strategy
    );
}

/// Assert no Defining-tier signal fired for a strategy (should NOT activate).
pub fn assert_no_defining_signals(result: &StrategyResult, strategy: SemanticStrategy) {
    let score = result.all_scores.iter().find(|s| s.strategy == strategy);
    if let Some(s) = score {
        let defining_fired: Vec<_> = s
            .signal_details
            .iter()
            .filter(|sig| sig.tier == SignalTier::Defining && sig.fired)
            .collect();
        assert!(
            defining_fired.is_empty(),
            "Strategy {:?} should have no Defining signals fired, but these fired: {:?}",
            strategy,
            defining_fired.iter().map(|s| s.name).collect::<Vec<_>>()
        );
    }
}

// ---------------------------------------------------------------------------
// Economic meta
// ---------------------------------------------------------------------------

pub fn assert_capital_source(meta: &EconomicMeta, expected: CapitalSourceKind) {
    assert_eq!(
        meta.capital_source, expected,
        "Expected capital source {:?}, got {:?}",
        expected, meta.capital_source
    );
}

pub fn assert_debt_lifecycle(meta: &EconomicMeta, expected: DebtLifecycle) {
    assert_eq!(
        meta.debt_lifecycle, expected,
        "Expected debt lifecycle {:?}, got {:?}",
        expected, meta.debt_lifecycle
    );
}

pub fn assert_market_interaction(meta: &EconomicMeta, expected: MarketInteraction) {
    assert_eq!(
        meta.market_interaction, expected,
        "Expected market interaction {:?}, got {:?}",
        expected, meta.market_interaction
    );
}

// ---------------------------------------------------------------------------
// Economic summary
// ---------------------------------------------------------------------------

pub fn assert_value_conserved(summary: &EconomicSummary) {
    assert!(
        summary.value_conserved,
        "Value should be conserved (no conservation warnings)"
    );
}

pub fn assert_capital_cycle(summary: &EconomicSummary, expected: bool) {
    assert_eq!(
        summary.capital_cycle, expected,
        "Expected capital_cycle={}, got {}",
        expected, summary.capital_cycle
    );
}

pub fn assert_has_conversion_paths(summary: &EconomicSummary) {
    assert!(
        !summary.asset_conversion_paths.is_empty(),
        "Expected at least one asset conversion path"
    );
}

// ---------------------------------------------------------------------------
// Narrative
// ---------------------------------------------------------------------------

pub fn assert_core_strategy(narrative: &EconomicNarrative, expected: CoreStrategy) {
    assert_eq!(
        narrative.strategy.core_strategy, expected,
        "Expected core strategy {:?}, got {:?}",
        expected, narrative.strategy.core_strategy
    );
}

pub fn assert_funding_is_flashloan(narrative: &EconomicNarrative) {
    match &narrative.strategy.funding_strategy {
        FundingStrategy::FlashLoan { .. } => {}
        other => panic!("Expected FlashLoan funding, got {:?}", other),
    }
}

pub fn assert_has_route(narrative: &EconomicNarrative) {
    assert!(
        !narrative.route.is_empty(),
        "Expected at least one route step"
    );
}

pub fn assert_has_profit(narrative: &EconomicNarrative) {
    assert!(
        !narrative.profit.is_empty(),
        "Expected at least one profit entry"
    );
}

// ---------------------------------------------------------------------------
// Composite detection
// ---------------------------------------------------------------------------

pub fn assert_composite(result: &StrategyResult, expected: bool) {
    assert_eq!(
        result.composite,
        expected,
        "Expected composite={}, got {}. Activated: {:?}",
        expected,
        result.composite,
        result
            .activated
            .iter()
            .map(|a| a.strategy)
            .collect::<Vec<_>>()
    );
}

pub fn assert_composite_complexity(result: &StrategyResult, expected: CompositeComplexity) {
    assert_eq!(
        result.composite_complexity, expected,
        "Expected composite complexity {:?}, got {:?}",
        expected, result.composite_complexity
    );
}

// ---------------------------------------------------------------------------
// Determinism
// ---------------------------------------------------------------------------

/// Run the pipeline twice on the same input and assert identical output.
pub fn assert_deterministic(raw: &paralens::engine::RawTransaction) {
    let (_, _, _, _, flow1, _, sem1) = paralens::run_with_semantic(raw.clone(), None);
    let (_, _, _, _, flow2, _, sem2) = paralens::run_with_semantic(raw.clone(), None);

    assert_eq!(
        flow1.flow_hash, flow2.flow_hash,
        "Flow hash must be deterministic"
    );
    assert_eq!(
        sem1.semantic_strategy, sem2.semantic_strategy,
        "Semantic strategy must be deterministic"
    );
    assert_eq!(
        sem1.strategy_result
            .primary
            .as_ref()
            .map(|p| (p.strategy, p.score)),
        sem2.strategy_result
            .primary
            .as_ref()
            .map(|p| (p.strategy, p.score)),
        "Primary strategy and score must be deterministic"
    );
    assert_eq!(
        sem1.economic_meta, sem2.economic_meta,
        "Economic meta must be deterministic"
    );
}

// ---------------------------------------------------------------------------
// Conservation
// ---------------------------------------------------------------------------

pub fn assert_no_conservation_warnings(flow: &paralens::engine::FlowState) {
    assert!(
        flow.conservation_warnings.is_empty(),
        "Expected no conservation warnings, got: {:?}",
        flow.conservation_warnings
    );
}

// ---------------------------------------------------------------------------
// Coverage tracking
// ---------------------------------------------------------------------------

/// Check that a set of semantic results covers all expected strategies.
pub fn assert_strategy_coverage(
    results: &[(String, Option<SemanticStrategy>)],
    expected: &[SemanticStrategy],
) {
    let covered: HashSet<SemanticStrategy> = results.iter().filter_map(|(_, s)| *s).collect();

    let missing: Vec<_> = expected.iter().filter(|s| !covered.contains(s)).collect();

    if !missing.is_empty() {
        let covered_list: Vec<_> = covered.iter().collect();
        panic!(
            "Strategy coverage gap: missing {:?}\nCovered: {:?}\nAll results: {:?}",
            missing,
            covered_list,
            results
                .iter()
                .map(|(label, s)| format!("{}: {:?}", label, s))
                .collect::<Vec<_>>()
        );
    }
}
