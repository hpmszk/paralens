//! Wallet corpus — hermetic regression suite for the wallet analytics kernel
//! (`build_wallet_intel` → `WalletIntelReport`).
//!
//! Mirrors the transaction corpus discipline at wallet scope: every scenario is
//! built in memory (no RPC, no L0) and guarded by the wallet invariants below.
//! THE RULE applies here too — a new aggregation behavior lands with a fixture
//! that pins it.
//!
//! W1 replay is order-preserving by block (observation window spans min..max).
//! W2 every `episode.tx_hashes` is a subset of the classified set.
//! W3 all archetype confidences are in `[0, 100]`.
//! W4 a searcher (actor ≠ signer, arb signals) leads with the searcher archetype,
//!    never the retail archetype.
//! W5 aggregation is deterministic (same inputs → identical output).
//! W6 aggregation is replay-order-independent (shuffled input → identical report).

mod common;

use std::collections::BTreeSet;

use common::{base_row, meta, searcher_rows};
use paralens_wallet::presentation::intel_row::WalletClassifyRowV4;
use paralens_wallet::presentation::report::{build_wallet_intel, WalletIntelReport};

fn analyze(wallet: &str, rows: &[WalletClassifyRowV4]) -> WalletIntelReport {
    build_wallet_intel(&meta(wallet), rows)
}

#[test]
fn w1_replay_is_block_ordered() {
    // Rows presented out of block order must still yield an observation window
    // spanning min..max block — the kernel orders internally.
    let mut rows = searcher_rows("0xsigner1", "0xbot1", 5);
    rows.reverse();
    let a = analyze("0xsigner1", &rows);
    assert_eq!(a.observation.block_start, 1_000);
    assert_eq!(a.observation.block_end, 1_004);
    assert!(a.observation.block_start <= a.observation.block_end);
    // Episodes are block-ordered.
    for ep in &a.episodes {
        assert!(ep.start_block <= ep.end_block, "episode not block-ordered");
    }
}

#[test]
fn w2_episode_hashes_subset_of_classified() {
    let rows = searcher_rows("0xsigner2", "0xbot2", 6);
    let classified: BTreeSet<&str> = rows.iter().map(|r| r.hash.as_str()).collect();
    let a = analyze("0xsigner2", &rows);
    assert!(!a.episodes.is_empty(), "expected at least one episode");
    for ep in &a.episodes {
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
    for h in &a.archetype_hypotheses {
        assert!(
            h.confidence_pct <= 100,
            "archetype {} confidence {} out of range (W3)",
            h.archetype,
            h.confidence_pct
        );
    }
}

#[test]
fn w4_searcher_leads_and_is_not_retail() {
    // actor ≠ signer on every tx, single-tx blocks, cyclic-arb signal → the MEV
    // searcher archetype must lead, and it must never be labelled Retail.
    let rows = searcher_rows("0xsigner4", "0xbot4", 8);
    let a = analyze("0xsigner4", &rows);
    let top = a
        .archetype_hypotheses
        .first()
        .expect("at least one archetype hypothesis");
    assert!(
        top.archetype.contains("Searcher"),
        "searcher not the leading archetype (W4 violated): {}",
        top.archetype
    );
    assert!(
        !top.archetype.contains("Retail"),
        "searcher misclassified as Retail (W4 violated): {}",
        top.archetype
    );
}

#[test]
fn w5_aggregation_is_deterministic() {
    let rows = searcher_rows("0xsigner5", "0xbot5", 5);
    let a = analyze("0xsigner5", &rows);
    let b = analyze("0xsigner5", &rows);
    let ja = serde_json::to_string(&a).unwrap();
    let jb = serde_json::to_string(&b).unwrap();
    assert_eq!(ja, jb, "aggregation not deterministic (W5 violated)");
}

#[test]
fn w6_aggregation_is_order_independent() {
    let rows = searcher_rows("0xsigner6", "0xbot6", 7);
    let mut shuffled = rows.clone();
    shuffled.rotate_right(3);
    shuffled.reverse();
    let a = analyze("0xsigner6", &rows);
    let b = analyze("0xsigner6", &shuffled);
    // The report is derived from a chronological ordering of the rows, so shape
    // and verdict must be identical regardless of input order.
    let leading = |r: &WalletIntelReport| r.archetype_hypotheses.first().map(|h| h.archetype.clone());
    assert_eq!(leading(&a), leading(&b), "leading archetype changed with order (W6)");
    assert_eq!(a.observation.tx_count, b.observation.tx_count);
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap(),
        "report changed with input order (W6 violated)"
    );
}

#[test]
fn retail_wallet_does_not_lead_with_searcher() {
    // A discretionary trader: actor == signer, plain swaps, no arb signals.
    let rows: Vec<_> = (0..6)
        .map(|i| base_row("0xretail", 2_000 + i * 10, i as u32, "Swap"))
        .collect();
    let a = analyze("0xretail", &rows);
    let top = a
        .archetype_hypotheses
        .first()
        .expect("at least one archetype hypothesis");
    assert!(
        !top.archetype.contains("Searcher"),
        "retail wallet misclassified as searcher: {}",
        top.archetype
    );
}
