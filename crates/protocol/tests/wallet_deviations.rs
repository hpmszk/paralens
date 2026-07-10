//! Wallet-level behavior deviations — hermetic. Same honesty spine as the
//! market rules: no z without the wallet's own history, dormancy needs a
//! stored last-seen date, and the store learns each window.

use paralens::morpho::MorphoAction;
use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{
    detect_wallet_deviations, BaselineStore, ProtocolDefinition, ProtocolIntelReport, ProtocolTx,
    TxMorphoAction, MIN_BASELINE_DAYS,
};

const M1: &str = "0xmarket_one";

fn wtx(signer: &str, date: &str, usd: f64) -> ProtocolTx {
    ProtocolTx {
        tx_hash: format!("0x{signer}{date}{usd}"),
        block: 1,
        date: date.to_string(),
        signer: signer.to_string(),
        actor: signer.to_string(),
        intent: "Lending withdraw".to_string(),
        intent_label: String::new(),
        reverted: false,
        net_usd: Some(usd),
        realized_pnl_usd: None,
        tx_to: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        scoped_address: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        protocols: vec!["morpho_blue".to_string()],
        contracts_called: Vec::new(),
        tokens_in: Vec::new(),
        tokens_out: Vec::new(),
        behavioral_tags: Vec::new(),
        morpho_actions: vec![TxMorphoAction {
            market_id: M1.to_string(),
            action: MorphoAction::Withdraw,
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

/// A store with `days` of quiet flow history (~$100K/day) for `wallet`.
fn quiet_wallet_store(wallet: &str, days: usize) -> BaselineStore {
    let mut store = BaselineStore::new();
    let values = [90_000.0, 100_000.0, 110_000.0, 95_000.0, 105_000.0, 100_000.0];
    for i in 0..days {
        let date = format!("2026-05-{:02}", i + 1);
        store.record(&format!("wallet:{wallet}:flow"), &date, values[i % values.len()]);
        store.record(&format!("wallet:{wallet}:txs"), &date, 3.0);
    }
    store.known_wallets.insert(wallet.to_string());
    store
        .wallet_last_seen
        .insert(wallet.to_string(), format!("2026-05-{days:02}"));
    store
}

#[test]
fn flow_break_fires_against_the_wallets_own_baseline() {
    let mut store = quiet_wallet_store("0xw1", 6);
    let txs = vec![wtx("0xw1", "2026-06-08", 5_000_000.0)];
    let r = report(&txs);
    let devs = detect_wallet_deviations(&r, &txs, &mut store);
    let d = devs
        .iter()
        .find(|d| d.kind == "wallet_flow_break")
        .expect("a 50× day against a $100K baseline must fire");
    assert_eq!(d.subject, "0xw1");
    assert_eq!(d.severity, "high");
    assert!(d.z.unwrap() > 3.0);
    assert!(d.message.contains("its own"), "{}", d.message);
    // Window folded in: series carries the new day, last_seen advanced.
    assert!(store.series[&"wallet:0xw1:flow".to_string()].points.contains_key("2026-06-08"));
    assert_eq!(store.wallet_last_seen["0xw1"], "2026-06-08");
}

#[test]
fn no_z_without_the_wallets_own_history() {
    let mut store = quiet_wallet_store("0xw1", MIN_BASELINE_DAYS - 2);
    let txs = vec![wtx("0xw1", "2026-06-08", 5_000_000.0)];
    let r = report(&txs);
    let devs = detect_wallet_deviations(&r, &txs, &mut store);
    assert!(
        !devs.iter().any(|d| d.kind == "wallet_flow_break"),
        "thin per-wallet history must not produce a z-claim: {devs:?}"
    );
}

#[test]
fn small_days_never_break_even_on_quiet_baselines() {
    // A $60K day vs ~$100K baseline is *below* the wallet's norm — and even a
    // spiky-but-small day under the $50K floor must stay silent.
    let mut store = quiet_wallet_store("0xw1", 6);
    let txs = vec![wtx("0xw1", "2026-06-08", 30_000.0)];
    let r = report(&txs);
    let devs = detect_wallet_deviations(&r, &txs, &mut store);
    assert!(devs.iter().all(|d| d.kind != "wallet_flow_break"), "{devs:?}");
}

#[test]
fn dormant_reactivation_fires_once_then_clock_resets() {
    // Last seen 2026-05-06; returns 2026-06-08 (33 quiet days) with $2M.
    let mut store = quiet_wallet_store("0xw1", 6);
    let txs = vec![wtx("0xw1", "2026-06-08", 2_000_000.0)];
    let r = report(&txs);
    let devs = detect_wallet_deviations(&r, &txs, &mut store);
    let d = devs
        .iter()
        .find(|d| d.kind == "dormant_reactivation")
        .expect("33 quiet days + $2M day must fire");
    assert_eq!(d.severity, "high");
    assert!(d.message.contains("quiet day"), "{}", d.message);

    // Next day the wallet is active again — the clock reset, no repeat.
    let txs2 = vec![wtx("0xw1", "2026-06-09", 2_000_000.0)];
    let r2 = report(&txs2);
    let devs2 = detect_wallet_deviations(&r2, &txs2, &mut store);
    assert!(
        !devs2.iter().any(|d| d.kind == "dormant_reactivation"),
        "1 quiet day must not re-fire: {devs2:?}"
    );
}

#[test]
fn dormancy_needs_a_known_wallet_and_a_stored_clock() {
    // Unknown wallet: big day, no dormancy claim (it's a new_whale case, which
    // detect_and_update owns).
    let mut store = BaselineStore::new();
    let txs = vec![wtx("0xfresh", "2026-06-08", 2_000_000.0)];
    let r = report(&txs);
    let devs = detect_wallet_deviations(&r, &txs, &mut store);
    assert!(devs.iter().all(|d| d.kind != "dormant_reactivation"), "{devs:?}");
}

#[test]
fn wallet_behavior_heads_the_findings_strip() {
    use paralens_protocol::build_findings;

    let mut store = quiet_wallet_store("0xw1", 6);
    // Active yesterday → dormancy can't fire; only the flow break speaks.
    store.wallet_last_seen.insert("0xw1".to_string(), "2026-06-07".to_string());
    let txs = vec![wtx("0xw1", "2026-06-08", 5_000_000.0)];
    let mut r = report(&txs);
    r.deviations = detect_wallet_deviations(&r, &txs, &mut store);
    let findings = build_findings(&r);
    let wb: Vec<_> = findings.iter().filter(|f| f.kind == "wallet_behavior").collect();
    assert_eq!(wb.len(), 1, "one wallet-behavior headline: {findings:?}");
    assert!(wb[0].basis.contains("own rolling baseline"), "{}", wb[0].basis);
    // The generic deviation rule must not duplicate the same subject.
    assert!(
        !findings.iter().any(|f| f.kind == "deviation" && f.subject.as_deref() == Some("0xw1")),
        "wallet deviations are excluded from the generic pick: {findings:?}"
    );
}
