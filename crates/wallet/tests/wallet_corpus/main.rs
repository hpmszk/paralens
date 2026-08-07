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
