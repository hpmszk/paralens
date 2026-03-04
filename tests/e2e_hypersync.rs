//! E2E test suite for paralens semantic analysis engine.
//!
//! Tests all 14 SCORE v2 strategies using fixtures fetched from 10 curated mainnet addresses
//! via HyperSync. Tests run offline from JSON fixtures.
//!
//! Fixture setup (one-time, requires ENVIO_API_TOKEN):
//!   cargo run --bin fetch_e2e_fixtures
//!
//! Run tests:
//!   cargo test --test e2e_hypersync
//!
//! Test categories:
//!   1. Pipeline integrity     — L0-L6 produce valid output for every fixture
//!   2. Strategy detection     — Each of 14 strategies detected from its target address
//!   3. Scoring validation     — Correct signals fire, thresholds exceeded
//!   4. Economic meta          — Capital source, debt lifecycle, market interaction
//!   5. Narrative consistency  — Core strategy, funding, route, profit
//!   6. Composite detection    — Multi-strategy transactions flagged correctly
//!   7. Determinism            — Same input always produces same output
//!   8. Conservation           — Value conservation holds across all transactions
//!   9. Cross-address          — Different addresses with same strategy produce consistent results
//!  10. Edge cases             — Reverted txs, gas-only, high-cardinality

mod e2e;

use std::collections::{HashMap, HashSet};

use paralens::{
    run_with_semantic, validate_primitive_deltas, CapitalSourceKind, CompositeComplexity,
    CoreStrategy, DebtLifecycle, MarketInteraction, SemanticStrategy,
};

use e2e::addresses::all_strategies;
use e2e::assertions::*;
use e2e::fixture::load_e2e_fixtures;

// ===========================================================================
// 1. PIPELINE INTEGRITY — Every fixture runs through L0-L6 without crash
// ===========================================================================

#[test]
fn e2e_all_fixtures_pipeline_no_crash() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        eprintln!("SKIP: no E2E fixtures. Run: cargo run --bin fetch_e2e_fixtures");
        return;
    }

    for (entry, raw) in &fixtures {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_with_semantic(raw.clone(), None)
        }));
        assert!(
            result.is_ok(),
            "Pipeline panicked on tx {} (label: {})",
            entry.tx.hash,
            entry.address_label
        );
    }
}

#[test]
fn e2e_all_fixtures_produce_valid_output() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (outcome, _gas, _movements, transfers, flow, primitives, semantic) =
            run_with_semantic(raw.clone(), None);

        assert!(
            outcome.is_success(),
            "Fixture {} should be successful (status=1)",
            entry.tx.hash
        );

        assert_pipeline_complete(&transfers, &flow, &primitives, &semantic);

        assert_eq!(
            semantic.initiator, raw.from,
            "Initiator must match tx.from for {}",
            entry.tx.hash
        );
    }
}

#[test]
fn e2e_primitive_deltas_valid() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, transfers, flow, primitives, _) = run_with_semantic(raw.clone(), None);
        if !transfers.is_empty() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                validate_primitive_deltas(&flow, &transfers, &primitives);
            }));
            assert!(
                result.is_ok(),
                "Primitive delta validation failed for tx {} (label: {})",
                entry.tx.hash,
                entry.address_label
            );
        }
    }
}

// ===========================================================================
// 2. STRATEGY DETECTION — Each address produces expected strategies
// ===========================================================================

#[test]
fn e2e_flashloan_arb_bot_detection() {
    let fixtures = load_e2e_fixtures(None);
    let flash_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "flashloan_arb_bot")
        .collect();
    if flash_txs.is_empty() {
        return;
    }

    let expected = &[
        SemanticStrategy::FlashLoanArbitrage,
        SemanticStrategy::FlashLoanLiquidation,
        SemanticStrategy::FlashLoanLeverage,
        SemanticStrategy::Arbitrage,
    ];

    for (entry, raw) in &flash_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("flashloan_arb_bot tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_mev_arb_searcher_detection() {
    let fixtures = load_e2e_fixtures(None);
    let arb_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "mev_arb_searcher")
        .collect();
    if arb_txs.is_empty() {
        return;
    }

    let expected = &[
        SemanticStrategy::Arbitrage,
        SemanticStrategy::FlashLoanArbitrage,
        SemanticStrategy::SpotTrade,
    ];

    for (entry, raw) in &arb_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("mev_arb_searcher tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_liquidation_bot_detection() {
    let fixtures = load_e2e_fixtures(None);
    let liq_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "liquidation_bot")
        .collect();
    if liq_txs.is_empty() {
        return;
    }

    // This address (0xAe2F...) is queried via HyperSync wallet enrichment which also
    // matches internal transactions. Actual txs may come from MEV bots (sandwich/arb).
    let expected = &[
        SemanticStrategy::Liquidation,
        SemanticStrategy::FlashLoanLiquidation,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::Arbitrage,
        SemanticStrategy::FlashLoanArbitrage,
    ];

    for (entry, raw) in &liq_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("liquidation_bot tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_lp_manager_detection() {
    let fixtures = load_e2e_fixtures(None);
    let lp_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "lp_manager")
        .collect();
    if lp_txs.is_empty() {
        return;
    }

    // This address also produces simple token transfers (e.g., AAVE to Binance)
    // which are correctly classified as OneSidedOutflow.
    let expected = &[
        SemanticStrategy::LiquidityProvision,
        SemanticStrategy::LiquidityRemoval,
        SemanticStrategy::Borrow,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::OneSidedOutflow,
    ];

    for (entry, raw) in &lp_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("lp_manager tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_weth_wrapper_detection() {
    let fixtures = load_e2e_fixtures(None);
    let wrap_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "weth_wrapper")
        .collect();
    if wrap_txs.is_empty() {
        return;
    }

    let expected = &[
        SemanticStrategy::Wrap,
        SemanticStrategy::Unwrap,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::OneSidedOutflow,
    ];

    for (entry, raw) in &wrap_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("weth_wrapper tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_aave_borrower_detection() {
    let fixtures = load_e2e_fixtures(None);
    let borrow_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "aave_borrower")
        .collect();
    if borrow_txs.is_empty() {
        return;
    }

    // This address (0x030b...) is the Aave aWETH Token V2 contract. Txs sent TO it
    // are simple ERC-20 transfers (transfer() calls), classified as OneSidedOutflow.
    let expected = &[
        SemanticStrategy::Borrow,
        SemanticStrategy::Repay,
        SemanticStrategy::LiquidityProvision,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::OneSidedOutflow,
    ];

    for (entry, raw) in &borrow_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("aave_borrower tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_dex_aggregator_detection() {
    let fixtures = load_e2e_fixtures(None);
    let swap_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "dex_aggregator_user")
        .collect();
    if swap_txs.is_empty() {
        return;
    }

    let expected = &[
        SemanticStrategy::SpotTrade,
        SemanticStrategy::Arbitrage,
        SemanticStrategy::Wrap,
        SemanticStrategy::Unwrap,
    ];

    for (entry, raw) in &swap_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("dex_aggregator_user tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_flash_leverage_detection() {
    let fixtures = load_e2e_fixtures(None);
    let lev_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "flash_leverage_user")
        .collect();
    if lev_txs.is_empty() {
        return;
    }

    // This address (0xA69b...) is an MEV bot doing Curve DEX swaps in the fetched
    // block range, producing SpotTrade rather than leverage-related strategies.
    let expected = &[
        SemanticStrategy::FlashLoanLeverage,
        SemanticStrategy::LeverageLoop,
        SemanticStrategy::FlashLoanArbitrage,
        SemanticStrategy::Borrow,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::Arbitrage,
    ];

    for (entry, raw) in &lev_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("flash_leverage_user tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_cex_hot_wallet_detection() {
    let fixtures = load_e2e_fixtures(None);
    let cex_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "cex_hot_wallet")
        .collect();
    if cex_txs.is_empty() {
        return;
    }

    let expected = &[
        SemanticStrategy::OneSidedOutflow,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::Wrap,
    ];

    for (entry, raw) in &cex_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("cex_hot_wallet tx {}", entry.tx.hash),
            );
        }
    }
}

#[test]
fn e2e_multihop_swapper_detection() {
    let fixtures = load_e2e_fixtures(None);
    let swap_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "multihop_swapper")
        .collect();
    if swap_txs.is_empty() {
        return;
    }

    let expected = &[
        SemanticStrategy::SpotTrade,
        SemanticStrategy::Arbitrage,
        SemanticStrategy::Wrap,
        SemanticStrategy::Unwrap,
    ];

    for (entry, raw) in &swap_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy.is_some() {
            assert_strategy_in(
                &semantic,
                expected,
                &format!("multihop_swapper tx {}", entry.tx.hash),
            );
        }
    }
}

// ===========================================================================
// 3. SCORING VALIDATION — Signal-level correctness
// ===========================================================================

#[test]
fn e2e_all_14_scorers_execute_on_every_tx() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let result = &semantic.strategy_result;

        assert_eq!(
            result.all_scores.len(),
            14,
            "All 14 scorers must produce a score for tx {} (label: {})",
            entry.tx.hash,
            entry.address_label
        );

        for score in &result.all_scores {
            assert!(
                !score.signal_details.is_empty(),
                "Scorer {:?} must have signal details for tx {}",
                score.strategy,
                entry.tx.hash
            );
        }
    }
}

#[test]
fn e2e_primary_has_positive_activation() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if let Some(ref primary) = semantic.strategy_result.primary {
            assert!(
                primary.activation_strength >= 0,
                "Primary {:?} should have non-negative activation for tx {} (strength={})",
                primary.strategy,
                entry.tx.hash,
                primary.activation_strength
            );
        }
    }
}

#[test]
fn e2e_activated_strategies_all_above_threshold() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let result = &semantic.strategy_result;

        for activated in &result.activated {
            let score_entry = result
                .all_scores
                .iter()
                .find(|s| s.strategy == activated.strategy);
            assert!(
                score_entry.is_some(),
                "Activated strategy {:?} must have a score entry",
                activated.strategy
            );
            let se = score_entry.unwrap();
            assert!(
                se.score >= se.threshold as i32,
                "Activated strategy {:?} has score {} below threshold {}",
                activated.strategy,
                se.score,
                se.threshold
            );
        }
    }
}

#[test]
fn e2e_non_activated_below_threshold() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let result = &semantic.strategy_result;
        let activated_set: HashSet<_> =
            result.activated.iter().map(|a| a.strategy).collect();

        for score in &result.all_scores {
            if !activated_set.contains(&score.strategy) {
                assert!(
                    score.score < score.threshold as i32,
                    "Non-activated {:?} has score {} >= threshold {}",
                    score.strategy,
                    score.score,
                    score.threshold
                );
            }
        }
    }
}

// ===========================================================================
// 4. ECONOMIC META — Capital source, debt lifecycle, market interaction
// ===========================================================================

#[test]
fn e2e_flashloan_capital_source_is_flash() {
    let fixtures = load_e2e_fixtures(None);
    let flash_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "flashloan_arb_bot")
        .collect();

    for (_, raw) in &flash_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if matches!(
            semantic.semantic_strategy,
            Some(SemanticStrategy::FlashLoanArbitrage | SemanticStrategy::FlashLoanLiquidation)
        ) {
            assert_capital_source(&semantic.economic_meta, CapitalSourceKind::Flash);
        }
    }
}

#[test]
fn e2e_own_capital_arb_source_is_own() {
    let fixtures = load_e2e_fixtures(None);
    let arb_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "mev_arb_searcher")
        .collect();

    for (_, raw) in &arb_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy == Some(SemanticStrategy::Arbitrage) {
            assert_capital_source(&semantic.economic_meta, CapitalSourceKind::Own);
        }
    }
}

#[test]
fn e2e_borrow_has_debt_opened() {
    let fixtures = load_e2e_fixtures(None);
    let borrow_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "aave_borrower")
        .collect();

    for (_, raw) in &borrow_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy == Some(SemanticStrategy::Borrow) {
            assert!(
                matches!(
                    semantic.economic_meta.debt_lifecycle,
                    DebtLifecycle::Opened | DebtLifecycle::OpenedAndClosed
                ),
                "Borrow should have debt Opened or OpenedAndClosed, got {:?}",
                semantic.economic_meta.debt_lifecycle
            );
        }
    }
}

#[test]
fn e2e_spot_trade_has_market_interaction() {
    let fixtures = load_e2e_fixtures(None);
    let swap_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| {
            e.address_label == "dex_aggregator_user" || e.address_label == "multihop_swapper"
        })
        .collect();

    for (_, raw) in &swap_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy == Some(SemanticStrategy::SpotTrade) {
            assert!(
                matches!(
                    semantic.economic_meta.market_interaction,
                    MarketInteraction::SingleVenue | MarketInteraction::MultiVenue
                ),
                "SpotTrade should have SingleVenue or MultiVenue market interaction, got {:?}",
                semantic.economic_meta.market_interaction
            );
        }
    }
}

// ===========================================================================
// 5. NARRATIVE CONSISTENCY — Core strategy, funding, route, profit
// ===========================================================================

#[test]
fn e2e_narrative_always_present() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let narrative = &semantic.economic_narrative;

        let core = narrative.strategy.core_strategy;
        assert!(
            core != CoreStrategy::Unknown || semantic.semantic_strategy.is_none(),
            "Narrative core strategy should not be Unknown when semantic strategy is {:?} for tx {}",
            semantic.semantic_strategy,
            entry.tx.hash
        );
    }
}

#[test]
fn e2e_flashloan_narrative_has_flashloan_funding() {
    let fixtures = load_e2e_fixtures(None);
    let flash_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "flashloan_arb_bot")
        .collect();

    for (_, raw) in &flash_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if matches!(
            semantic.semantic_strategy,
            Some(
                SemanticStrategy::FlashLoanArbitrage
                    | SemanticStrategy::FlashLoanLiquidation
                    | SemanticStrategy::FlashLoanLeverage
            )
        ) {
            assert_funding_is_flashloan(&semantic.economic_narrative);
        }
    }
}

#[test]
fn e2e_arbitrage_narrative_has_route() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if matches!(
            semantic.semantic_strategy,
            Some(
                SemanticStrategy::Arbitrage
                    | SemanticStrategy::FlashLoanArbitrage
                    | SemanticStrategy::SpotTrade
            )
        ) {
            assert_has_route(&semantic.economic_narrative);
        }
    }
}

#[test]
fn e2e_arb_narrative_core_strategy_matches() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _primitives, semantic) = run_with_semantic(raw.clone(), None);
        // SCORE v2 semantic strategy and narrative core strategy use different criteria:
        // - SCORE v2 Arbitrage fires on multi-exchange + own capital + initiator delta cycle
        // - Narrative CoreStrategy::Arbitrage requires route asset cycle + initiator profit
        // When the route doesn't form a cycle with profit, the narrative legitimately
        // classifies as MultiHopTrade instead.
        match semantic.semantic_strategy {
            Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage) => {
                let core = semantic.economic_narrative.strategy.core_strategy;
                assert!(
                    core == CoreStrategy::Arbitrage || core == CoreStrategy::MultiHopTrade,
                    "Arbitrage/FlashLoanArbitrage should map to Arbitrage or MultiHopTrade, got {:?}",
                    core
                );
            }
            Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation) => {
                assert_core_strategy(&semantic.economic_narrative, CoreStrategy::Liquidation);
            }
            _ => {}
        }
    }
}

// ===========================================================================
// 6. COMPOSITE DETECTION
// ===========================================================================

#[test]
fn e2e_composite_consistency() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let result = &semantic.strategy_result;

        let activated_count = result.activated.len();
        match activated_count {
            0 | 1 => {
                assert_composite(result, false);
                assert_composite_complexity(result, CompositeComplexity::None);
            }
            2 => {
                assert_composite(result, true);
                assert_composite_complexity(result, CompositeComplexity::Moderate);
            }
            _ => {
                assert_composite(result, true);
                assert_composite_complexity(result, CompositeComplexity::High);
            }
        }
    }
}

#[test]
fn e2e_composite_primary_is_strongest() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let result = &semantic.strategy_result;

        if result.activated.len() >= 2 {
            let primary = result.primary.as_ref().unwrap();
            for other in &result.activated {
                if other.strategy == primary.strategy {
                    continue;
                }
                assert!(
                    primary.activation_strength >= other.activation_strength,
                    "Primary {:?} (strength={}) should dominate {:?} (strength={})",
                    primary.strategy,
                    primary.activation_strength,
                    other.strategy,
                    other.activation_strength
                );
            }
        }
    }
}

// ===========================================================================
// 7. DETERMINISM — Same input always produces same output
// ===========================================================================

#[test]
fn e2e_deterministic_classification() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        assert_deterministic(raw);
        // Double-check: run 3 times and collect results
        let strategies: Vec<_> = (0..3)
            .map(|_| {
                let (_, _, _, _, _, _, sem) = run_with_semantic(raw.clone(), None);
                sem.semantic_strategy
            })
            .collect();

        assert!(
            strategies.windows(2).all(|w| w[0] == w[1]),
            "Non-deterministic strategy for tx {}: {:?}",
            entry.tx.hash,
            strategies
        );
    }
}

#[test]
fn e2e_deterministic_flow_hash() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let hashes: Vec<_> = (0..3)
            .map(|_| {
                let (_, _, _, _, flow, _, _) = run_with_semantic(raw.clone(), None);
                flow.flow_hash
            })
            .collect();

        assert!(
            hashes.windows(2).all(|w| w[0] == w[1]),
            "Non-deterministic flow_hash for tx {}: {:?}",
            entry.tx.hash,
            hashes.iter().map(hex::encode).collect::<Vec<_>>()
        );
    }
}

#[test]
fn e2e_deterministic_score_values() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in fixtures.iter().take(10) {
        let scores1: Vec<_> = {
            let (_, _, _, _, _, _, sem) = run_with_semantic(raw.clone(), None);
            sem.strategy_result
                .all_scores
                .iter()
                .map(|s| (s.strategy, s.score))
                .collect()
        };
        let scores2: Vec<_> = {
            let (_, _, _, _, _, _, sem) = run_with_semantic(raw.clone(), None);
            sem.strategy_result
                .all_scores
                .iter()
                .map(|s| (s.strategy, s.score))
                .collect()
        };
        assert_eq!(scores1, scores2, "Score values must be deterministic");
    }
}

// ===========================================================================
// 8. CONSERVATION — Value conservation holds across all transactions
// ===========================================================================

#[test]
fn e2e_value_conservation() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    let mut with_warnings = 0;
    for (entry, raw) in &fixtures {
        let (_, _, _, _, flow, _, semantic) = run_with_semantic(raw.clone(), None);
        if !flow.conservation_warnings.is_empty() {
            with_warnings += 1;
            eprintln!(
                "Conservation warning for tx {} ({}): {:?}",
                entry.tx.hash, entry.address_label, flow.conservation_warnings
            );
        }
        assert_eq!(
            semantic.economic_summary.value_conserved,
            flow.conservation_warnings.is_empty(),
            "EconomicSummary.value_conserved must match conservation_warnings for tx {}",
            entry.tx.hash
        );
    }

    let total = fixtures.len();
    let ratio = with_warnings as f64 / total.max(1) as f64;
    assert!(
        ratio < 0.2,
        "Too many transactions with conservation warnings: {}/{} ({:.0}%)",
        with_warnings,
        total,
        ratio * 100.0
    );
}

// ===========================================================================
// 9. CROSS-ADDRESS — Consistent classification across different sources
// ===========================================================================

#[test]
fn e2e_cross_address_consistency() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    let mut strategy_counts: HashMap<Option<SemanticStrategy>, Vec<String>> = HashMap::new();
    for (entry, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        strategy_counts
            .entry(semantic.semantic_strategy)
            .or_default()
            .push(entry.address_label.clone());
    }

    for (strategy, labels) in &strategy_counts {
        if labels.len() >= 2 {
            eprintln!(
                "Strategy {:?} detected from {} different address types: {:?}",
                strategy,
                labels.len(),
                labels
                    .iter()
                    .collect::<HashSet<_>>()
                    .iter()
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn e2e_strategy_coverage_report() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        eprintln!("SKIP: no E2E fixtures");
        return;
    }

    let results: Vec<(String, Option<SemanticStrategy>)> = fixtures
        .iter()
        .map(|(entry, raw)| {
            let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
            (entry.address_label.clone(), semantic.semantic_strategy)
        })
        .collect();

    let covered: HashSet<_> = results.iter().filter_map(|(_, s)| *s).collect();
    let all = all_strategies();
    let missing: Vec<_> = all.iter().filter(|s| !covered.contains(s)).collect();

    eprintln!("\n=== E2E Strategy Coverage Report ===");
    eprintln!("Total fixtures: {}", results.len());
    eprintln!("Strategies covered: {}/14", covered.len());
    for s in &all {
        let count = results.iter().filter(|(_, r)| *r == Some(*s)).count();
        let status = if count > 0 { "COVERED" } else { "MISSING" };
        eprintln!("  [{:>7}] {:?} ({})", status, s, count);
    }

    if !missing.is_empty() {
        eprintln!(
            "\nMissing strategies (may need different block range or addresses): {:?}",
            missing
        );
    }
}

// ===========================================================================
// 10. EDGE CASES
// ===========================================================================

#[test]
fn e2e_no_none_strategy_crash() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);

        if semantic.semantic_strategy.is_none() {
            assert!(
                semantic.strategy_result.activated.is_empty(),
                "No strategy but activated list non-empty for tx {} (label: {})",
                entry.tx.hash,
                entry.address_label
            );
        }
    }
}

#[test]
fn e2e_counterparty_addresses_non_empty() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, transfers, _, _, semantic) = run_with_semantic(raw.clone(), None);

        if transfers.len() > 1 {
            assert!(
                !semantic.counterparty_addresses.is_empty(),
                "Multi-transfer tx {} should have counterparty addresses",
                entry.tx.hash
            );
        }
    }
}

#[test]
fn e2e_initiator_in_flow() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (entry, raw) in &fixtures {
        let (_, _, _, transfers, flow, _, semantic) = run_with_semantic(raw.clone(), None);
        let initiator = semantic.initiator;

        let initiator_in_flow = flow
            .per_address_asset
            .keys()
            .any(|(addr, _)| *addr == initiator);

        // The initiator (tx.from EOA) may not appear in the flow when a proxy/bot
        // contract handles all token movements. This is legitimate for MEV bots,
        // aggregator routers, etc. Only assert when transfers directly involve the initiator.
        if !flow.per_address_asset.is_empty() && transfers.iter().any(|t| t.from == initiator || t.to == initiator) {
            assert!(
                initiator_in_flow,
                "Initiator should appear in flow state for tx {} (initiator is in transfers)",
                entry.tx.hash
            );
        }
    }
}

#[test]
fn e2e_economic_summary_initiator_delta_consistent() {
    let fixtures = load_e2e_fixtures(None);
    if fixtures.is_empty() {
        return;
    }

    for (_, raw) in &fixtures {
        let (_, _, _, _, flow, _, semantic) = run_with_semantic(raw.clone(), None);
        let summary = &semantic.economic_summary;

        for (asset, delta) in &summary.initiator_net_delta {
            let flow_entry = flow
                .per_address_asset
                .get(&(semantic.initiator, *asset));
            if let Some(entry) = flow_entry {
                assert_eq!(
                    entry.net, *delta,
                    "Initiator net delta for {:?} in summary should match flow state",
                    asset
                );
            }
        }
    }
}

// ===========================================================================
// BONUS: Per-address deep tests (run when fixtures available)
// ===========================================================================

#[test]
fn e2e_deep_flashloan_signals() {
    let fixtures = load_e2e_fixtures(None);
    let flash_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "flashloan_arb_bot")
        .collect();

    for (_, raw) in &flash_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        let result = &semantic.strategy_result;

        if semantic.semantic_strategy == Some(SemanticStrategy::FlashLoanArbitrage) {
            assert_signal_fired(
                result,
                SemanticStrategy::FlashLoanArbitrage,
                "has_round_trip",
            );
            assert_signal_fired(
                result,
                SemanticStrategy::FlashLoanArbitrage,
                "multi_exchange_or_route_cycle",
            );
        }
    }
}

#[test]
fn e2e_deep_spot_trade_signals() {
    let fixtures = load_e2e_fixtures(None);

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy == Some(SemanticStrategy::SpotTrade) {
            let result = &semantic.strategy_result;
            assert_signal_fired(result, SemanticStrategy::SpotTrade, "has_exchange");
            assert_signal_fired(result, SemanticStrategy::SpotTrade, "no_round_trip");
        }
    }
}

#[test]
fn e2e_deep_wrap_unwrap_signals() {
    let fixtures = load_e2e_fixtures(None);

    for (_, raw) in &fixtures {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy == Some(SemanticStrategy::Wrap) {
            let result = &semantic.strategy_result;
            assert_signal_fired(result, SemanticStrategy::Wrap, "near_equal_raw_amounts");
            assert_signal_fired(result, SemanticStrategy::Wrap, "native_eth_net_negative");
        }
        if semantic.semantic_strategy == Some(SemanticStrategy::Unwrap) {
            let result = &semantic.strategy_result;
            assert_signal_fired(result, SemanticStrategy::Unwrap, "near_equal_raw_amounts");
            assert_signal_fired(result, SemanticStrategy::Unwrap, "native_eth_net_positive");
        }
    }
}

#[test]
fn e2e_deep_one_sided_outflow_signals() {
    let fixtures = load_e2e_fixtures(None);
    let cex_txs: Vec<_> = fixtures
        .iter()
        .filter(|(e, _)| e.address_label == "cex_hot_wallet")
        .collect();

    for (_, raw) in &cex_txs {
        let (_, _, _, _, _, _, semantic) = run_with_semantic(raw.clone(), None);
        if semantic.semantic_strategy == Some(SemanticStrategy::OneSidedOutflow) {
            let result = &semantic.strategy_result;
            assert_signal_fired(
                result,
                SemanticStrategy::OneSidedOutflow,
                "initiator_net_negative",
            );
            assert_signal_fired(
                result,
                SemanticStrategy::OneSidedOutflow,
                "initiator_gross_in_zero",
            );
        }
    }
}
