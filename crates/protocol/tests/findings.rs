//! Decision-language findings — hermetic. The core property is materiality
//! honesty: a headline only ships when the numbers behind it are real money,
//! and every finding carries its priced-coverage basis.

use paralens::morpho::MorphoAction;
use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{
    build_findings, ProtocolDefinition, ProtocolIntelReport, ProtocolTx, TxMorphoAction,
};

const M1: &str = "0xmarket_one";
const M2: &str = "0xmarket_two";

fn tx(
    signer: &str,
    date: &str,
    intent: &str,
    action: MorphoAction,
    market: &str,
    usd: Option<f64>,
) -> ProtocolTx {
    ProtocolTx {
        tx_hash: format!("0x{signer}{date}{intent}{market}{}", usd.unwrap_or(0.0)),
        block: 1,
        date: date.to_string(),
        signer: signer.to_string(),
        actor: signer.to_string(),
        intent: intent.to_string(),
        intent_label: String::new(),
        reverted: false,
        net_usd: usd,
        realized_pnl_usd: None,
        tx_to: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        scoped_address: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        protocols: vec!["morpho_blue".to_string()],
        contracts_called: Vec::new(),
        tokens_in: Vec::new(),
        tokens_out: Vec::new(),
        behavioral_tags: Vec::new(),
        morpho_actions: vec![TxMorphoAction {
            market_id: market.to_string(),
            action,
            on_behalf: Some(signer.to_string()),
            counterparty: None,
        }],
        tx_selector: "0x5c2bea49".to_string(),
        reverted_market_id: None,
        batch_legs: Vec::new(),
    }
}

fn report(txs: &[ProtocolTx]) -> ProtocolIntelReport {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    ProtocolIntelReport::build_v2(&def, txs, 10, None, &|_| None, &Default::default())
}

/// A market where one wallet owns the exit side of $2M withdraw flow.
fn whale_exit_feed() -> Vec<ProtocolTx> {
    let mut txs = vec![
        tx("0xw1", "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(3_000_000.0)),
        // Whale exit: $1.8M of $2M withdraw flow (90% top-1).
        tx("0xw1", "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M1, Some(1_800_000.0)),
        tx("0xw2", "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M1, Some(150_000.0)),
        tx("0xw3", "2026-06-03", "Lending withdraw", MorphoAction::Withdraw, M1, Some(50_000.0)),
    ];
    // A thin market with total exit flow of $100 — same 90%+ concentration,
    // but immaterial: must NOT produce a headline.
    txs.push(tx("0xw4", "2026-06-01", "Lending deposit", MorphoAction::Supply, M2, Some(200.0)));
    txs.push(tx("0xw4", "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M2, Some(95.0)));
    txs.push(tx("0xw5", "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M2, Some(5.0)));
    txs
}

#[test]
fn exit_dependence_fires_only_above_materiality() {
    let r = report(&whale_exit_feed());
    let findings = build_findings(&r);
    let exit: Vec<_> = findings.iter().filter(|f| f.kind == "exit_dependence").collect();
    assert_eq!(exit.len(), 1, "only the $2M market clears the bar: {findings:?}");
    let f = exit[0];
    assert_eq!(f.severity, "high");
    assert_eq!(f.subject.as_deref(), Some(M1));
    assert!(f.headline.contains("90%"), "top-1 share in the statement: {}", f.headline);
    assert!(f.basis.contains("priced"), "basis carries the priced caveat: {}", f.basis);
}

/// The whale feed plus enough small distinct wallets that "top-10 share" is a
/// statement about concentration, not an artifact of a tiny user base.
fn broad_whale_feed() -> Vec<ProtocolTx> {
    let mut txs = whale_exit_feed();
    for i in 0..60 {
        txs.push(tx(
            &format!("0xsmall{i:02}"),
            "2026-06-01",
            "Lending deposit",
            MorphoAction::Supply,
            M1,
            Some(100.0),
        ));
    }
    txs
}

#[test]
fn flow_concentration_speaks_when_top10_holds_half() {
    // One whale dominates priced flow across a real user base → fires high.
    let r = report(&broad_whale_feed());
    assert!(r.users.unique >= 50, "precondition: real user base");
    let findings = build_findings(&r);
    let f = findings
        .iter()
        .find(|f| f.kind == "flow_concentration")
        .expect("concentration finding");
    assert_eq!(f.severity, "high");
    assert!(f.headline.contains("10 wallets"));
}

#[test]
fn concentration_needs_a_real_user_base() {
    // Five wallets total: top-10 share is arithmetic, not a finding.
    let r = report(&whale_exit_feed());
    assert!(r.users.unique < 50, "precondition: tiny user base");
    let findings = build_findings(&r);
    assert!(
        !findings.iter().any(|f| f.kind == "flow_concentration"),
        "concentration must not headline a tiny user base: {findings:?}"
    );
}

#[test]
fn dust_bad_debt_does_not_headline() {
    let mut r = report(&whale_exit_feed());
    r.liquidations.by_market = vec![paralens_protocol::LiquidationMarketStat {
        market_id: M1.to_string(),
        liquidations: 1,
        failed_attempts: 0,
        seized_usd: None,
        bad_debt_usd: Some(3.0),
        failed_cluster: false,
    }];
    let findings = build_findings(&r);
    assert!(
        !findings.iter().any(|f| f.kind == "bad_debt_realized"),
        "dust bad debt must not headline: {findings:?}"
    );
    // Material bad debt does.
    r.liquidations.by_market[0].bad_debt_usd = Some(5_000.0);
    let findings = build_findings(&r);
    assert!(findings.iter().any(|f| f.kind == "bad_debt_realized"));
}

#[test]
fn failed_liquidation_cluster_becomes_a_rate_statement() {
    let mut txs = whale_exit_feed();
    // One executed liquidation + three reverted attempts (selector-detected).
    txs.push(tx("0xbot", "2026-06-03", "Liquidate", MorphoAction::Liquidate, M1, Some(1_000.0)));
    for i in 0..3 {
        let mut t = tx("0xbot", "2026-06-03", "Reverted", MorphoAction::Liquidate, M1, None);
        t.reverted = true;
        t.tx_selector = "0xd8eabcb8".to_string();
        t.reverted_market_id = Some(M1.to_string());
        t.morpho_actions.clear(); // reverted calls emit no logs
        t.tx_hash = format!("0xfail{i}");
        txs.push(t);
    }
    let r = report(&txs);
    assert!(r.liquidations.failed_cluster, "precondition");
    let findings = build_findings(&r);
    let f = findings
        .iter()
        .find(|f| f.kind == "failed_liquidations")
        .expect("failed-liquidation finding");
    assert_eq!(f.severity, "high");
    assert!(f.headline.contains("3 failed"), "{}", f.headline);
    assert!(f.headline.contains("75%"), "3 of 4 attempts revert: {}", f.headline);
}

#[test]
fn velocity_needs_a_material_trailing_mean() {
    // Trailing days of ~$100 then a $150K day → huge ratio on a near-zero base.
    // The guard must swallow it (this is the 1.7M× absurdity pin).
    let txs = vec![
        tx("0xw1", "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(1_000_000.0)),
        tx("0xw2", "2026-06-01", "Lending withdraw", MorphoAction::Withdraw, M1, Some(100.0)),
        tx("0xw3", "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M1, Some(120.0)),
        tx("0xw4", "2026-06-03", "Lending withdraw", MorphoAction::Withdraw, M1, Some(150_000.0)),
    ];
    let r = report(&txs);
    let v = r.markets[0].withdrawal_velocity.as_ref().expect("velocity computed");
    assert!(v.ratio > 100.0, "precondition: absurd in-window ratio");
    let findings = build_findings(&r);
    assert!(
        !findings.iter().any(|f| f.kind == "withdrawal_velocity"),
        "near-zero trailing mean must not headline: {findings:?}"
    );
}

#[test]
fn quiet_feed_produces_no_noise() {
    // Two wallets, modest balanced flow, no cluster — and a two-wallet "top-10
    // concentration" is structural arithmetic, gated by the min-user bar.
    let txs = vec![
        tx("0xw1", "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(1_000.0)),
        tx("0xw2", "2026-06-02", "Lending deposit", MorphoAction::Supply, M1, Some(1_200.0)),
    ];
    let r = report(&txs);
    let findings = build_findings(&r);
    assert!(findings.is_empty(), "a quiet feed must stay silent: {findings:?}");
}

#[test]
fn findings_serialize_into_the_report() {
    let mut r = report(&whale_exit_feed());
    r.findings = build_findings(&r);
    let json = r.to_json().unwrap();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let arr = v["findings"].as_array().expect("findings array present");
    assert!(!arr.is_empty());
    assert!(arr[0]["headline"].is_string());
    assert!(arr[0]["basis"].is_string());
    assert!(arr[0]["severity"].is_string());
}
