//! Protocol-intelligence report — hermetic verification over a synthetic,
//! protocol-scoped Morpho activity CSV. Proves the aggregation mechanics:
//! usage rollups, PnL-first smart-money ranking, and exclusion of flagged /
//! infrastructure addresses.

use std::path::PathBuf;

use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{load_protocol_txs_from_csv, ProtocolDefinition, ProtocolIntelReport};

const MORPHO: &str = "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb";
const USER_A: &str = "0xaaaa000000000000000000000000000000000001";
const USER_B: &str = "0xbbbb000000000000000000000000000000000002";
const USER_C: &str = "0xcccc000000000000000000000000000000000003";
const FLAGGED: &str = "0x3e37f4a10d771ba9de44b6d301410b1bedea65d0"; // JaredFromSubway exploiter
const INFRA: &str = "0x4838b106fce9647bdf1e7877bf73ce8b0bad5f97"; // Titan Builder

fn sample() -> Vec<paralens_protocol::ProtocolTx> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("morpho_sample.csv");
    load_protocol_txs_from_csv(&path).expect("load sample csv")
}

#[test]
fn morpho_definition_from_registry_has_the_singleton() {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    assert_eq!(def.contracts.len(), 1);
    assert!(def.contains(MORPHO));
    assert_eq!(def.id.as_str(), "morpho_blue");
}

#[test]
fn usage_aggregates_all_protocol_txs() {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    let txs = sample();
    let report = ProtocolIntelReport::build(&def, &txs, 25);

    // Every row targets the Morpho singleton, so all are attributed.
    assert_eq!(report.observed_txs, 6);
    let u = &report.usage;
    assert_eq!(u.total_txs, 6);
    assert_eq!(u.reverted_txs, 0);
    // Distinct signers: A, B, C, flagged, infra.
    assert_eq!(u.unique_users, 5);
    // Intent counts must sum to the total.
    let intent_sum: usize = u.intents.iter().map(|i| i.count).sum();
    assert_eq!(intent_sum, 6);
    // 5 of 6 rows are priced.
    assert!((u.priced_tx_pct - (5.0 / 6.0 * 100.0)).abs() < 0.01);
}

#[test]
fn smart_money_excludes_flagged_and_infra_and_ranks_by_pnl() {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    let txs = sample();
    let report = ProtocolIntelReport::build(&def, &txs, 25);

    let wallets: Vec<&str> = report.smart_money.iter().map(|e| e.wallet.as_str()).collect();
    // Flagged exploiter and infra builder must never appear on the leaderboard,
    // even though the flagged wallet has the largest (fake) PnL in the data.
    assert!(!wallets.contains(&FLAGGED), "flagged address must be excluded");
    assert!(!wallets.contains(&INFRA), "infra address must be excluded");
    // Exactly the three real users remain.
    assert_eq!(report.smart_money.len(), 3);

    // Ranking is PnL-first: B ($500) > A ($200) > C (unpriced).
    assert_eq!(report.smart_money[0].wallet, USER_B);
    assert_eq!(report.smart_money[0].realized_pnl_usd, Some(500.0));
    assert_eq!(report.smart_money[1].wallet, USER_A);
    assert_eq!(report.smart_money[2].wallet, USER_C);

    // User A's two txs aggregate.
    assert_eq!(report.smart_money[1].tx_count, 2);
}

#[test]
fn report_serializes_to_json() {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    let report = ProtocolIntelReport::build(&def, &sample(), 25);
    let json = report.to_json().expect("serialize");
    assert!(json.contains("\"morpho_blue\""));
    assert!(json.contains("\"smart_money\""));
    assert!(json.contains("\"usage\""));
}
