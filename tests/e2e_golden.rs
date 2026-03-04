//! Production validation: ground-truth golden tests.
//!
//! Every transaction in this suite has a hand-verified expected strategy from Etherscan.
//! If ANY test fails, it means the engine is misclassifying a real transaction —
//! this is a production-blocking regression.
//!
//! Fixture setup (one-time, requires ENVIO_API_TOKEN):
//!   cargo run --bin fetch_golden_fixtures
//!
//! Run tests:
//!   cargo test --test e2e_golden
//!
//! Coverage guarantees:
//!   - All 14 SCORE v2 strategies have at least 1 ground-truth transaction
//!   - Each assertion is EXACT (not "one of"), ensuring no false classifications
//!   - Confidence metrics flag weak detections before they become misclassifications
//!   - Determinism is verified for every golden transaction

mod e2e;

use std::collections::{HashMap, HashSet};

use paralens::{
    run_with_semantic, validate_primitive_deltas, CapitalSourceKind, MarketInteraction,
    SemanticStrategy,
};

use e2e::fixture::load_golden_fixtures;

fn parse_strategy(s: &str) -> Option<SemanticStrategy> {
    match s {
        "SpotTrade" => Some(SemanticStrategy::SpotTrade),
        "Arbitrage" => Some(SemanticStrategy::Arbitrage),
        "FlashLoanArbitrage" => Some(SemanticStrategy::FlashLoanArbitrage),
        "FlashLoanLiquidation" => Some(SemanticStrategy::FlashLoanLiquidation),
        "FlashLoanLeverage" => Some(SemanticStrategy::FlashLoanLeverage),
        "Liquidation" => Some(SemanticStrategy::Liquidation),
        "LeverageLoop" => Some(SemanticStrategy::LeverageLoop),
        "LiquidityProvision" => Some(SemanticStrategy::LiquidityProvision),
        "LiquidityRemoval" => Some(SemanticStrategy::LiquidityRemoval),
        "Wrap" => Some(SemanticStrategy::Wrap),
        "Unwrap" => Some(SemanticStrategy::Unwrap),
        "Borrow" => Some(SemanticStrategy::Borrow),
        "Repay" => Some(SemanticStrategy::Repay),
        "OneSidedOutflow" => Some(SemanticStrategy::OneSidedOutflow),
        "None" => None,
        _ => None,
    }
}

// ===========================================================================
// 1. EXACT MATCH — Every golden tx must classify to its verified strategy
// ===========================================================================

#[test]
fn golden_exact_strategy_match() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        eprintln!("SKIP: no golden fixtures. Run: cargo run --bin fetch_golden_fixtures");
        return;
    }

    let mut pass = 0;
    let mut fail = 0;
    let mut failures: Vec<String> = Vec::new();

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw, None);

        let expected = parse_strategy(&gf.expected_strategy);
        let actual = semantic.semantic_strategy;

        if actual == expected {
            pass += 1;
        } else {
            fail += 1;
            let actual_str = actual
                .map(|s| format!("{:?}", s))
                .unwrap_or_else(|| "None".to_string());
            failures.push(format!(
                "  {} expected={} actual={} protocol={} desc={}",
                gf.tx_hash, gf.expected_strategy, actual_str, gf.protocol, gf.description
            ));
        }
    }

    if !failures.is_empty() {
        panic!(
            "Golden test FAILED: {}/{} misclassified.\n\nMisclassifications:\n{}",
            fail,
            fixtures.len(),
            failures.join("\n")
        );
    }

    eprintln!(
        "Golden test PASSED: {}/{} correct classifications",
        pass,
        fixtures.len()
    );
}

// ===========================================================================
// 2. FULL STRATEGY COVERAGE — All 14 strategies must be represented
// ===========================================================================

#[test]
fn golden_all_14_strategies_covered() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    let all_strategies = vec![
        "SpotTrade",
        "Arbitrage",
        "FlashLoanArbitrage",
        "FlashLoanLiquidation",
        "FlashLoanLeverage",
        "Liquidation",
        "LeverageLoop",
        "LiquidityProvision",
        "LiquidityRemoval",
        "Wrap",
        "Unwrap",
        "Borrow",
        "Repay",
        "OneSidedOutflow",
    ];

    let covered: HashSet<String> = fixtures
        .iter()
        .map(|f| f.expected_strategy.clone())
        .collect();

    let missing: Vec<_> = all_strategies
        .iter()
        .filter(|s| !covered.contains(**s))
        .collect();

    assert!(
        missing.is_empty(),
        "Golden corpus missing strategies: {:?}\nCovered: {:?}",
        missing,
        covered
    );
}

// ===========================================================================
// 3. CONFIDENCE AUDIT — Flag weak classifications (low activation strength)
// ===========================================================================

const MIN_ACTIVATION_STRENGTH: i32 = 3;
const MIN_DOMINANCE_MARGIN: i32 = 2;

#[test]
fn golden_confidence_audit() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    let mut weak_detections: Vec<String> = Vec::new();
    let mut narrow_margins: Vec<String> = Vec::new();

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw, None);

        let sr = &semantic.strategy_result;

        if let Some(ref primary) = sr.primary {
            if primary.activation_strength < MIN_ACTIVATION_STRENGTH {
                weak_detections.push(format!(
                    "  {} {:?} strength={} (min={})",
                    gf.tx_hash, primary.strategy, primary.activation_strength, MIN_ACTIVATION_STRENGTH
                ));
            }

            if sr.activated.len() >= 2 {
                let mut sorted: Vec<_> = sr.activated.iter().collect();
                sorted.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
                let margin = sorted[0].activation_strength - sorted[1].activation_strength;
                if margin < MIN_DOMINANCE_MARGIN {
                    narrow_margins.push(format!(
                        "  {} {:?} vs {:?} margin={} (min={})",
                        gf.tx_hash,
                        sorted[0].strategy,
                        sorted[1].strategy,
                        margin,
                        MIN_DOMINANCE_MARGIN
                    ));
                }
            }
        }
    }

    if !weak_detections.is_empty() {
        eprintln!(
            "WARNING: {} weak detections (strength < {}):\n{}",
            weak_detections.len(),
            MIN_ACTIVATION_STRENGTH,
            weak_detections.join("\n")
        );
    }

    if !narrow_margins.is_empty() {
        eprintln!(
            "WARNING: {} narrow margins (< {}):\n{}",
            narrow_margins.len(),
            MIN_DOMINANCE_MARGIN,
            narrow_margins.join("\n")
        );
    }

    // Fail if >25% of golden txs have weak detections — that's a systemic problem
    let total = fixtures.len();
    let weak_ratio = weak_detections.len() as f64 / total.max(1) as f64;
    assert!(
        weak_ratio < 0.25,
        "Too many weak detections: {}/{} ({:.0}%). Scorer thresholds may need tuning.",
        weak_detections.len(),
        total,
        weak_ratio * 100.0
    );
}

// ===========================================================================
// 4. DETERMINISM — Every golden tx must produce identical results across runs
// ===========================================================================

#[test]
fn golden_determinism() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);

        let results: Vec<_> = (0..3)
            .map(|_| {
                let (_, _, _, _, flow, _, sem) = run_with_semantic(raw.clone(), None);
                (
                    flow.flow_hash,
                    sem.semantic_strategy,
                    sem.strategy_result
                        .primary
                        .as_ref()
                        .map(|p| (p.strategy, p.score)),
                    sem.strategy_result
                        .all_scores
                        .iter()
                        .map(|s| (s.strategy, s.score))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();

        for pair in results.windows(2) {
            assert_eq!(
                pair[0].0, pair[1].0,
                "Non-deterministic flow_hash for golden tx {}",
                gf.tx_hash
            );
            assert_eq!(
                pair[0].1, pair[1].1,
                "Non-deterministic strategy for golden tx {}",
                gf.tx_hash
            );
            assert_eq!(
                pair[0].2, pair[1].2,
                "Non-deterministic primary for golden tx {}",
                gf.tx_hash
            );
            assert_eq!(
                pair[0].3, pair[1].3,
                "Non-deterministic scores for golden tx {}",
                gf.tx_hash
            );
        }
    }
}

// ===========================================================================
// 5. PRIMITIVE INTEGRITY — Validate primitive deltas for every golden tx
// ===========================================================================

#[test]
fn golden_primitive_deltas() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);
        let (_, _, _, transfers, flow, primitives, _) = run_with_semantic(raw, None);
        if !transfers.is_empty() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                validate_primitive_deltas(&flow, &transfers, &primitives);
            }));
            assert!(
                result.is_ok(),
                "Primitive delta validation failed for golden tx {} ({})",
                gf.tx_hash,
                gf.description
            );
        }
    }
}

// ===========================================================================
// 6. ECONOMIC META CONSISTENCY — Verify meta-layer matches strategy
// ===========================================================================

#[test]
fn golden_economic_meta_consistency() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw, None);
        let meta = &semantic.economic_meta;

        match semantic.semantic_strategy {
            Some(
                SemanticStrategy::FlashLoanArbitrage
                | SemanticStrategy::FlashLoanLiquidation
                | SemanticStrategy::FlashLoanLeverage,
            ) => {
                assert_eq!(
                    meta.capital_source,
                    CapitalSourceKind::Flash,
                    "Flash loan strategy {} should have Flash capital source, got {:?}",
                    gf.tx_hash,
                    meta.capital_source
                );
            }
            Some(SemanticStrategy::Arbitrage | SemanticStrategy::Liquidation) => {
                assert_eq!(
                    meta.capital_source,
                    CapitalSourceKind::Own,
                    "Own-capital strategy {} should have Own capital source, got {:?}",
                    gf.tx_hash,
                    meta.capital_source
                );
            }
            _ => {}
        }

        match semantic.semantic_strategy {
            Some(SemanticStrategy::SpotTrade | SemanticStrategy::Arbitrage) => {
                assert!(
                    meta.market_interaction != MarketInteraction::None,
                    "Trading strategy {} should have market interaction, got {:?}",
                    gf.tx_hash,
                    meta.market_interaction
                );
            }
            _ => {}
        }
    }
}

// ===========================================================================
// 7. SIGNAL CORRECTNESS — Verify key signals fire for each strategy type
// ===========================================================================

#[test]
fn golden_signal_correctness() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw, None);
        let sr = &semantic.strategy_result;

        let find_signal = |strategy: SemanticStrategy, name: &str| -> Option<bool> {
            sr.all_scores
                .iter()
                .find(|s| s.strategy == strategy)
                .and_then(|s| s.signal_details.iter().find(|sig| sig.name == name))
                .map(|sig| sig.fired)
        };

        match semantic.semantic_strategy {
            Some(SemanticStrategy::FlashLoanArbitrage) => {
                assert_eq!(
                    find_signal(SemanticStrategy::FlashLoanArbitrage, "has_round_trip"),
                    Some(true),
                    "FlashLoanArbitrage {} must have has_round_trip signal",
                    gf.tx_hash
                );
            }
            Some(SemanticStrategy::SpotTrade) => {
                assert_eq!(
                    find_signal(SemanticStrategy::SpotTrade, "has_exchange"),
                    Some(true),
                    "SpotTrade {} must have has_exchange signal",
                    gf.tx_hash
                );
                assert_eq!(
                    find_signal(SemanticStrategy::SpotTrade, "no_round_trip"),
                    Some(true),
                    "SpotTrade {} must have no_round_trip signal",
                    gf.tx_hash
                );
            }
            Some(SemanticStrategy::OneSidedOutflow) => {
                assert_eq!(
                    find_signal(SemanticStrategy::OneSidedOutflow, "initiator_net_negative"),
                    Some(true),
                    "OneSidedOutflow {} must have initiator_net_negative signal",
                    gf.tx_hash
                );
            }
            Some(SemanticStrategy::Wrap) => {
                assert_eq!(
                    find_signal(SemanticStrategy::Wrap, "near_equal_raw_amounts"),
                    Some(true),
                    "Wrap {} must have near_equal_raw_amounts signal",
                    gf.tx_hash
                );
                assert_eq!(
                    find_signal(SemanticStrategy::Wrap, "native_eth_net_negative"),
                    Some(true),
                    "Wrap {} must have native_eth_net_negative signal",
                    gf.tx_hash
                );
            }
            Some(SemanticStrategy::Unwrap) => {
                assert_eq!(
                    find_signal(SemanticStrategy::Unwrap, "near_equal_raw_amounts"),
                    Some(true),
                    "Unwrap {} must have near_equal_raw_amounts signal",
                    gf.tx_hash
                );
                assert_eq!(
                    find_signal(SemanticStrategy::Unwrap, "native_eth_net_positive"),
                    Some(true),
                    "Unwrap {} must have native_eth_net_positive signal",
                    gf.tx_hash
                );
            }
            _ => {}
        }
    }
}

// ===========================================================================
// 8. PRODUCTION READINESS REPORT — Summary of classification quality
// ===========================================================================

#[test]
fn golden_production_readiness_report() {
    let fixtures = load_golden_fixtures(None);
    if fixtures.is_empty() {
        eprintln!("SKIP: no golden fixtures");
        return;
    }

    let mut by_strategy: HashMap<String, (usize, usize)> = HashMap::new();
    let mut total_strength: i64 = 0;
    let mut strength_count: usize = 0;

    for gf in &fixtures {
        let raw = e2e::fixture::replay_tx_to_raw(&gf.tx);
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw, None);

        let actual = semantic
            .semantic_strategy
            .map(|s| format!("{:?}", s))
            .unwrap_or_else(|| "None".to_string());
        let correct = actual == gf.expected_strategy;

        let entry = by_strategy
            .entry(gf.expected_strategy.clone())
            .or_insert((0, 0));
        entry.1 += 1;
        if correct {
            entry.0 += 1;
        }

        if let Some(ref primary) = semantic.strategy_result.primary {
            total_strength += primary.activation_strength as i64;
            strength_count += 1;
        }
    }

    eprintln!("\n=== PRODUCTION READINESS REPORT ===");
    eprintln!("Total golden transactions: {}", fixtures.len());

    let total_correct: usize = by_strategy.values().map(|(c, _)| c).sum();
    let total_count: usize = by_strategy.values().map(|(_, t)| t).sum();
    let accuracy = total_correct as f64 / total_count.max(1) as f64 * 100.0;
    eprintln!("Overall accuracy: {}/{} ({:.1}%)", total_correct, total_count, accuracy);

    let avg_strength = if strength_count > 0 {
        total_strength as f64 / strength_count as f64
    } else {
        0.0
    };
    eprintln!("Average activation strength: {:.1}", avg_strength);

    eprintln!("\nPer-strategy accuracy:");
    let mut strategies: Vec<_> = by_strategy.iter().collect();
    strategies.sort_by_key(|(name, _)| (*name).clone());
    for (name, (correct, total)) in &strategies {
        let pct = *correct as f64 / (*total.max(&1)) as f64 * 100.0;
        let status = if *correct == *total { "OK" } else { "FAIL" };
        eprintln!("  [{:>4}] {:<25} {}/{} ({:.0}%)", status, name, correct, total, pct);
    }

    // Production threshold: 100% accuracy on golden corpus
    assert_eq!(
        total_correct, total_count,
        "Production readiness FAILED: {}/{} golden transactions misclassified. \
         Fix misclassifications before deploying.",
        total_count - total_correct,
        total_count
    );
}
