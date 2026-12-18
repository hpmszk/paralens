//! Wallet corpus — hermetic regression suite for the wallet engine
//! (`analyze_wallet` → `WalletAnalysis`/`WalletKind` + chain smart money).
//!
//! Mirrors the transaction corpus discipline at wallet scope: every scenario is
//! built in memory (no RPC, no L0) and guarded by the wallet invariants W1–W6
//! listed below. THE RULE applies here too — a new wallet-engine behavior lands
//! with a fixture that pins it.
//!
//! W1 replay is order-preserving by block.
//! W2 every `episode.tx_hashes` is a subset of the classified set.
//! W3 all archetype/classification confidences are in `[0, 100]`.
//! W4 a searcher (actor ≠ signer, arb signals) is never classified Retail.
//! W5 analysis is deterministic (same inputs → identical output).
//! W6 analysis is replay-order-independent (shuffled input → identical verdict).
//! W7 a levered lending wallet is classified on its capital, not its execution.
//! W8 position feature dimensions stay inside their documented ranges.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{base_row, meta, searcher_rows};
use paralens_wallet::smart_money::build_chain_smart_money;
use paralens_wallet::wallet_engine::{
    analyze_wallet, WalletAnalysis, WalletAnalyzeOptions, WalletKind,
};

fn opts() -> WalletAnalyzeOptions {
    WalletAnalyzeOptions {
        chain_id: 1,
        latest_prices: BTreeMap::new(),
    }
}

fn analyze(
    wallet: &str,
    rows: &[paralens_wallet::presentation::intel_row::WalletClassifyRowV4],
) -> WalletAnalysis {
    analyze_wallet(&meta(wallet), rows, &[], &opts())
}

#[test]
fn w1_replay_is_block_ordered() {
    // Rows presented out of block order must still yield an observation window
    // spanning min..max block — the engine orders internally.
    let mut rows = searcher_rows("0xsigner1", "0xbot1", 5);
    rows.reverse();
    let a = analyze("0xsigner1", &rows);
    assert_eq!(a.intel.observation.block_start, 1_000);
    assert_eq!(a.intel.observation.block_end, 1_004);
    assert!(a.intel.observation.block_start <= a.intel.observation.block_end);
    // Episodes are block-ordered.
    for ep in &a.intel.episodes {
        assert!(ep.start_block <= ep.end_block, "episode not block-ordered");
    }
}

#[test]
fn w2_episode_hashes_subset_of_classified() {
    let rows = searcher_rows("0xsigner2", "0xbot2", 6);
    let classified: BTreeSet<&str> = rows.iter().map(|r| r.hash.as_str()).collect();
    let a = analyze("0xsigner2", &rows);
    assert!(
        !a.intel.episodes.is_empty(),
        "expected at least one episode"
    );
    for ep in &a.intel.episodes {
        for h in &ep.tx_hashes {
            assert!(
                classified.contains(h.as_str()),
                "episode hash {h} not in classified set (W2 violated)"
            );
        }
    }
}

#[test]
fn w3_confidences_in_range() {
    let rows = searcher_rows("0xsigner3", "0xbot3", 4);
    let a = analyze("0xsigner3", &rows);
    assert!(a.classification.confidence_pct <= 100);
    for h in &a.intel.archetype_hypotheses {
        assert!(
            h.confidence_pct <= 100,
            "archetype {} confidence {} out of range (W3)",
            h.archetype,
            h.confidence_pct
        );
    }
    for (_, conf) in &a.classification.alternates {
        assert!(*conf <= 100, "alternate confidence out of range (W3)");
    }
}

#[test]
fn w4_searcher_is_not_retail() {
    // actor ≠ signer on every tx, single-tx blocks, cyclic-arb signal → the MEV
    // searcher archetype must win, and it must never be labelled Retail.
    let rows = searcher_rows("0xsigner4", "0xbot4", 8);
    let a = analyze("0xsigner4", &rows);
    assert_ne!(
        a.classification.primary_kind,
        WalletKind::RetailTrader,
        "searcher misclassified as Retail (W4 violated): {:?}",
        a.classification.primary_kind
    );
    assert_eq!(a.classification.primary_kind, WalletKind::SearcherArbitrage);
}

#[test]
fn w5_analysis_is_deterministic() {
    let rows = searcher_rows("0xsigner5", "0xbot5", 5);
    let a = analyze("0xsigner5", &rows);
    let b = analyze("0xsigner5", &rows);
    let ja = serde_json::to_string(&a).unwrap();
    let jb = serde_json::to_string(&b).unwrap();
    assert_eq!(ja, jb, "analysis not deterministic (W5 violated)");
}

#[test]
fn w6_analysis_is_order_independent() {
    let rows = searcher_rows("0xsigner6", "0xbot6", 7);
    let mut shuffled = rows.clone();
    shuffled.rotate_right(3);
    shuffled.reverse();
    let a = analyze("0xsigner6", &rows);
    let b = analyze("0xsigner6", &shuffled);
    assert_eq!(
        a.classification.primary_kind, b.classification.primary_kind,
        "verdict changed with input order (W6 violated)"
    );
    assert_eq!(a.economics.total_pnl_usd, b.economics.total_pnl_usd);
    assert_eq!(a.intel.observation.tx_count, b.intel.observation.tx_count);
}

#[test]
fn retail_wallet_classifies_as_trader_not_searcher() {
    // A discretionary trader: actor == signer, plain swaps, no arb signals.
    let rows: Vec<_> = (0..6)
        .map(|i| base_row("0xretail", 2_000 + i * 10, i as u32, "Swap"))
        .collect();
    let a = analyze("0xretail", &rows);
    assert_ne!(a.classification.primary_kind, WalletKind::SearcherArbitrage);
}

#[test]
fn smart_money_ranks_and_excludes() {
    // Two analyzed wallets; with no priced records both have None PnL, so ranking
    // falls to activity — the busier wallet ranks first. Neither is flagged/infra,
    // so both survive the exclusion filter.
    let busy = analyze("0xsignerbusy", &searcher_rows("0xsignerbusy", "0xbotb", 10));
    let quiet = analyze(
        "0xsignerquiet",
        &searcher_rows("0xsignerquiet", "0xbotq", 2),
    );
    let board = build_chain_smart_money(&[quiet, busy], 10);
    assert_eq!(board.len(), 2, "both wallets should rank");
    assert_eq!(
        board[0].wallet, "0xsignerbusy",
        "busier wallet should rank first"
    );
    // Sellable, not raw, PnL is the ranking basis — unpriced here, so both None.
    assert!(board.iter().all(|e| e.total_pnl_usd.is_none()));
}

/// W7 — a levered lending wallet is classified on its capital, not on its
/// (absent) execution signals.
///
/// Before the position-aware features existed, every archetype scorer was
/// execution-shaped — flash loans, cyclic arbitrage, one-tx-per-block — so a
/// wallet that supplied, borrowed against it and did nothing else scored
/// nothing anywhere and fell through to `Unknown`. This pins that it does not.
#[test]
fn w7_a_levered_lending_wallet_is_classified_as_levered_lender() {
    use alloy_primitives::{Address, B256};

    let wallet = "0x0000000000000000000000000000000000000abc";
    let address: Address = wallet.parse().expect("address");
    let rows = vec![
        base_row(wallet, 1_000, 0, "LendingDeposit"),
        base_row(wallet, 1_001, 0, "Borrow"),
        base_row(wallet, 1_002, 0, "LendingDeposit"),
    ];
    let records = common::levered_records(address, B256::repeat_byte(0x7a));

    let a = analyze_wallet(&meta(wallet), &rows, &records, &opts());

    assert_eq!(a.classification.primary_kind, WalletKind::LeveredLender);

    // The position state the verdict rests on is carried in the artifact.
    assert_eq!(a.position_features.venues, 1);
    assert_eq!(a.position_features.levered_venues, 1);
    assert_eq!(
        a.position_features.supply_after_borrow_cycles, 1,
        "supply at 1002 followed the borrow at 1001"
    );
    // Supply and debt are separate balances that never net against each other.
    assert_eq!(a.positions.accounts.len(), 2);
    assert!(a
        .classification
        .evidence
        .iter()
        .any(|e| e.contains("debt beside supply")));
}

/// W8 — the position dimensions are present in the feature vector and stay
/// inside their documented ranges.
#[test]
fn w8_position_features_are_in_range() {
    use alloy_primitives::{Address, B256};

    let wallet = "0x0000000000000000000000000000000000000abd";
    let address: Address = wallet.parse().expect("address");
    let rows = vec![base_row(wallet, 1_000, 0, "LendingDeposit")];
    let records = common::levered_records(address, B256::repeat_byte(0x7b));
    let a = analyze_wallet(&meta(wallet), &rows, &records, &opts());

    let v = a.features.to_vec();
    assert_eq!(v.len(), 18, "13 execution + 5 position dimensions");
    for (name, value) in [
        ("levered_venue_pct", a.features.levered_venue_pct),
        ("position_persistence", a.features.position_persistence),
        ("position_exit_pct", a.features.position_exit_pct),
        (
            "retained_exposure_ratio",
            a.features.retained_exposure_ratio,
        ),
    ] {
        assert!((0.0..=1.0).contains(&value), "{name} out of range: {value}");
    }
    assert!(a.features.supply_after_borrow_cycles >= 0.0);
}
