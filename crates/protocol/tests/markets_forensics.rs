//! Market intelligence + liquidation forensics — hermetic verification over a
//! synthetic protocol feed carrying the schema-91 Morpho columns.

use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{load_protocol_txs_from_csv, ProtocolDefinition, ProtocolIntelReport};

const M1: &str = "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MORPHO: &str = "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb";

const HEADER: &str = "date,block,tx_hash,category,subcategory,signer,actor,net_usd,realized_pnl_usd,reverted,tx_to,wallet_address,protocols,contracts_called,token_in_syms,token_out_syms,behavioral_tags,morpho_market_ids,morpho_actions,morpho_on_behalf,morpho_counterparties,tx_selector,reverted_market_id,batch_legs";

fn row(
    date: &str,
    hash: &str,
    category: &str,
    signer: &str,
    net_usd: &str,
    reverted: bool,
    action: &str, // "" for none
    selector: &str,
    legs: &str,
) -> String {
    let (ids, acts, ob, cp) = if action.is_empty() {
        ("", "", "", "")
    } else {
        (M1, action, signer, "-")
    };
    let reverted_market_id = if reverted && selector == "0xd8eabcb8" { M1 } else { "" };
    // batch_legs may contain commas → always quoted.
    format!(
        "{date},1,{hash},{category},{category},{signer},{signer},{net_usd},—,{reverted},{MORPHO},{MORPHO},morpho_blue,,USDC,,,{ids},{acts},{ob},{cp},{selector},{reverted_market_id},\"{legs}\"",
    )
}

fn feed() -> Vec<paralens_protocol::ProtocolTx> {
    let mut csv = vec![HEADER.to_string()];
    // Supplies: w1 $1000, w2 $2000, w3 $3000 (inflow 6000).
    csv.push(row("2026-06-01", "0xs1", "Lending deposit", "0xw1", "$1000", false, "Supply", "0xa99aad89", ""));
    csv.push(row("2026-06-01", "0xs2", "Lending deposit", "0xw2", "$2000", false, "Supply", "0xa99aad89", ""));
    csv.push(row("2026-06-02", "0xs3", "Lending deposit", "0xw3", "$3000", false, "Supply", "0xa99aad89", ""));
    // Withdraws: d1 $500 (w3), d2 $500 (w2), d3 $5000 (w1) → velocity 5000/500 = 10;
    // top1 exit = 5000/6000 ≈ 83%.
    csv.push(row("2026-06-01", "0xd1", "Lending withdraw", "0xw3", "$500", false, "Withdraw", "0x5c2bea49", ""));
    csv.push(row("2026-06-02", "0xd2", "Lending withdraw", "0xw2", "$500", false, "Withdraw", "0x5c2bea49", ""));
    csv.push(row("2026-06-03", "0xd3", "Lending withdraw", "0xw1", "$5000", false, "Withdraw", "0x5c2bea49", ""));
    // Borrow: w4 $700 (outflow) → net flow = 6000 − 6700 = −700 → cooling.
    csv.push(row("2026-06-02", "0xb1", "Borrow", "0xw4", "$700", false, "Borrow", "0x50d8cd4b", ""));
    // Liquidation INSIDE a batch (unpriced): must count as batch-embedded.
    let legs = format!(
        r#"[{{""motif_kind"":""Liquidate"",""action"":""Liquidate"",""market_id"":""{M1}"",""assets"":""0x64""}}]"#
    );
    csv.push(row("2026-06-03", "0xliq1", "Batch / multi-action", "0xbot1", "—", false, "Liquidate", "0x174dea71", &legs));
    // Three FAILED liquidation attempts (reverted → no logs; selector is the signal).
    for i in 0..3 {
        csv.push(row("2026-06-03", &format!("0xf{i}"), "Reverted", "0xbot1", "—", true, "", "0xd8eabcb8", ""));
    }

    let path = std::env::temp_dir().join("paralens-markets-forensics-test.csv");
    std::fs::write(&path, csv.join("\n")).unwrap();
    let txs = load_protocol_txs_from_csv(&path).unwrap();
    let _ = std::fs::remove_file(path);
    txs
}

fn build(txs: &[paralens_protocol::ProtocolTx]) -> ProtocolIntelReport {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    ProtocolIntelReport::build_v2(&def, txs, 10, None, &|_| None, &Default::default())
}

#[test]
fn market_rollup_flows_concentration_velocity() {
    let txs = feed();
    let report = build(&txs);
    assert_eq!(report.markets.len(), 1, "one market in the feed");
    let m = &report.markets[0];
    assert_eq!(m.market_id, M1);
    assert_eq!(m.label_confidence, "unresolved", "no registry → honest badge");
    // 3 supplies + 3 withdraws + 1 borrow + 1 liquidate (reverted rows excluded).
    assert_eq!(m.actions_total, 8);
    assert_eq!(m.unique_users, 5);
    // Net flow: 6000 in − (6000 withdraw + 700 borrow) out = −700 → cooling.
    assert!((m.net_flow_usd.unwrap() - -700.0).abs() < 1.0);
    assert_eq!(m.trend, "cooling");
    // Concentration: w1 owns 5000 of 6000 withdraw flow.
    assert!((m.concentration.top1_withdraw_pct - 83.33).abs() < 0.5);
    assert!((m.concentration.top3_withdraw_pct - 100.0).abs() < 0.01);
    assert_eq!(m.concentration.withdrawing_wallets, 3);
    // Velocity: last day 5000 vs mean(500, 500) = 500 → ratio 10.
    let v = m.withdrawal_velocity.as_ref().expect("velocity");
    assert!((v.ratio - 10.0).abs() < 0.01);
    assert_eq!(v.unit, "usd");
    // 7 of 8 actions priced (the liquidation is unpriced).
    assert!((m.usd_attributed_pct - 87.5).abs() < 0.1);
    // Top mover = the $5000 exiter.
    assert_eq!(m.top_movers[0], "0xw1");
}

#[test]
fn market_labels_resolve_via_registry_tokens() {
    use paralens::morpho::{MarketParams, MarketRegistry};

    let loan: alloy_primitives::Address = "0x00000000000000000000000000000000000000aa".parse().unwrap();
    let coll: alloy_primitives::Address = "0x00000000000000000000000000000000000000bb".parse().unwrap();
    let mut registry = MarketRegistry::new();
    registry.markets.insert(
        M1.parse().unwrap(),
        MarketParams {
            loan_token: loan,
            collateral_token: coll,
            oracle: alloy_primitives::Address::ZERO,
            irm: alloy_primitives::Address::ZERO,
            lltv: alloy_primitives::U256::from(860_000_000_000_000_000u64),
        },
    );
    registry.tokens.insert(loan, "USDC".into());
    registry.tokens.insert(coll, "wstETH".into());

    let txs = feed();
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    // The morpho bin's wiring: symbols come from the registry's own token cache.
    let symbol_of = |a: alloy_primitives::Address| registry.symbol_of(a);
    let report =
        ProtocolIntelReport::build_v2(&def, &txs, 10, Some(&registry), &symbol_of, &Default::default());

    let m = &report.markets[0];
    assert_eq!(m.label, "wstETH/USDC · 86%");
    assert_eq!(m.label_confidence, "resolved");
    assert_eq!(report.data_quality.unresolved_markets, 0);
}

#[test]
fn liquidation_forensics_counts_batch_and_failed() {
    let txs = feed();
    let report = build(&txs);
    let l = &report.liquidations;
    assert_eq!(l.total, 1);
    assert_eq!(l.batch_embedded, 1, "the Batch-intent liquidation counts");
    assert_eq!(l.failed_attempts, 3, "reverted liquidate-selector txs");
    assert!(l.failed_cluster, "≥3 failures = cluster");
    let bot = &l.by_liquidator[0];
    assert_eq!(bot.wallet, "0xbot1");
    assert_eq!(bot.liquidations, 1);
    assert_eq!(bot.failed_attempts, 3);
    assert!((bot.revert_rate - 0.75).abs() < 0.01);
    assert_eq!(l.by_market[0].market_id, M1);
    assert_eq!(l.by_market[0].liquidations, 1);
    assert_eq!(l.by_market[0].failed_attempts, 3);
}

#[test]
fn risk_flags_exit_pressure_and_cluster() {
    let txs = feed();
    let report = build(&txs);
    // Cooling + top-3 exit ≥50% → exit pressure.
    assert_eq!(report.risk.exit_pressure_markets, vec![M1.to_string()]);
    assert!(report.risk.failed_liquidation_cluster);
    assert!((report.risk.top_withdraw_velocity_ratio.unwrap() - 10.0).abs() < 0.01);
    // 3 reverted of 11 total.
    assert!((report.risk.revert_rate - 3.0 / 11.0).abs() < 0.01);
}

#[test]
fn velocity_ratio_ignores_near_zero_trailing_means() {
    // Trailing days of ~$10 then a big day → an absurd ratio on a noise base.
    // The risk summary must not surface it (this pins the 1.7M× bug).
    let mut csv = vec![HEADER.to_string()];
    csv.push(row("2026-06-01", "0xs1", "Lending deposit", "0xw1", "$100000", false, "Supply", "0xa99aad89", ""));
    csv.push(row("2026-06-01", "0xd1", "Lending withdraw", "0xw2", "$10", false, "Withdraw", "0x5c2bea49", ""));
    csv.push(row("2026-06-02", "0xd2", "Lending withdraw", "0xw3", "$12", false, "Withdraw", "0x5c2bea49", ""));
    csv.push(row("2026-06-03", "0xd3", "Lending withdraw", "0xw1", "$50000", false, "Withdraw", "0x5c2bea49", ""));
    let path = std::env::temp_dir().join("paralens-velocity-noise-test.csv");
    std::fs::write(&path, csv.join("\n")).unwrap();
    let txs = load_protocol_txs_from_csv(&path).unwrap();
    let _ = std::fs::remove_file(path);

    let report = build(&txs);
    let v = report.markets[0].withdrawal_velocity.as_ref().expect("velocity computed");
    assert!(v.ratio > 1000.0, "precondition: degenerate in-window ratio");
    assert_eq!(
        report.risk.top_withdraw_velocity_ratio, None,
        "near-zero trailing mean must not headline the risk summary"
    );
}

#[test]
fn report_v2_serializes_with_wedge_sections() {
    let txs = feed();
    let json = build(&txs).to_json().unwrap();
    for key in ["\"markets\"", "\"liquidations\"", "\"risk\"", "\"data_quality\"", "\"usage\""] {
        assert!(json.contains(key), "missing section {key}");
    }
}

#[test]
fn pre_schema_feed_gets_honest_caveat() {
    // A feed with NO morpho columns → empty markets + an explicit caveat.
    let csv = format!(
        "{HEADER}\n2026-06-01,1,0xa,Borrow,Borrow,0xw1,0xw1,$100,—,false,{MORPHO},{MORPHO},morpho_blue,,,,,,,,,,,"
    );
    let path = std::env::temp_dir().join("paralens-pre-schema-test.csv");
    std::fs::write(&path, csv).unwrap();
    let txs = load_protocol_txs_from_csv(&path).unwrap();
    let _ = std::fs::remove_file(path);
    let report = build(&txs);
    assert!(report.markets.is_empty());
    assert!(report
        .data_quality
        .caveats
        .iter()
        .any(|c| c.contains("re-fetch")));
}

#[test]
fn brief_renders_risk_first_with_data_quality_footer() {
    let txs = feed();
    let report = build(&txs);
    let md = paralens_protocol::render_brief(&report, "Test Brief");
    // Risk flags lead; the wedge signals appear; the footer is always present.
    let risk_pos = md.find("## Risk flags").unwrap();
    let market_pos = md.find("## Markets").unwrap();
    assert!(risk_pos < market_pos, "risk section renders before markets");
    assert!(md.contains("EXIT PRESSURE"));
    assert!(md.contains("FAILED-LIQUIDATION CLUSTER"));
    assert!(md.contains("WITHDRAWAL VELOCITY") && md.contains("10.0×"));
    assert!(md.contains("1 inside batches"));
    assert!(md.contains("## Data quality"));
    assert!(md.contains("⚠"), "caveats surface in the footer");
}
