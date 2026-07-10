//! Baselines & deviations — hermetic. The core property is statistical
//! honesty: no z-scored claim without a real baseline, and the store learns
//! each window so alerts don't repeat.

use paralens::morpho::MorphoAction;
use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{
    detect_and_update, BaselineStore, ProtocolDefinition, ProtocolIntelReport, ProtocolTx,
    TxMorphoAction, MIN_BASELINE_DAYS,
};

const M1: &str = "0xmarket_one";

fn withdraw_tx(signer: &str, date: &str, usd: f64) -> ProtocolTx {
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

/// A store with `days` of quiet withdraw history (mean ≈ 500) for M1.
fn quiet_store(days: usize) -> BaselineStore {
    let mut store = BaselineStore::new();
    let values = [400.0, 500.0, 600.0, 450.0, 550.0, 500.0, 480.0];
    for i in 0..days {
        let date = format!("2026-05-{:02}", i + 1);
        store.record(&format!("market:{M1}:withdraw"), &date, values[i % values.len()]);
        store.record(&format!("market:{M1}:top3_exit_pct"), &date, 30.0);
    }
    store
}

#[test]
fn no_z_claims_without_enough_baseline() {
    // A huge spike with only 3 days of history must fire NO z-scored deviation.
    let mut store = quiet_store(MIN_BASELINE_DAYS - 2);
    let r = report(&[withdraw_tx("0xw1", "2026-06-08", 50_000.0)]);
    let devs = detect_and_update(&r, &mut store);
    assert!(
        devs.iter().all(|d| d.z.is_none()),
        "no z-score may be emitted on a thin baseline, got {devs:?}"
    );
    assert!(
        !devs.iter().any(|d| d.kind == "withdrawal_velocity"),
        "velocity deviation requires a baseline"
    );
}

#[test]
fn withdrawal_spike_fires_high_z_against_quiet_baseline() {
    let mut store = quiet_store(6);
    let r = report(&[withdraw_tx("0xw1", "2026-06-08", 5_000.0)]);
    let devs = detect_and_update(&r, &mut store);
    let v = devs
        .iter()
        .find(|d| d.kind == "withdrawal_velocity")
        .expect("spike must fire against a quiet baseline");
    assert_eq!(v.severity, "high");
    assert!(v.z.unwrap() > 3.0, "z = {:?}", v.z);
    assert_eq!(v.subject, M1);
    // Concentration jump fires too: 100% today vs 30% baseline (constant series
    // has sd 0 → guarded; our baseline is constant 30 → sd 0 → must NOT fire).
    assert!(
        !devs.iter().any(|d| d.kind == "concentration_jump"),
        "constant-baseline sd=0 must not produce a z"
    );
    // The window folded into the store: next identical day is less anomalous.
    assert!(store
        .series
        .get(&format!("market:{M1}:withdraw"))
        .unwrap()
        .points
        .contains_key("2026-06-08"));
}

#[test]
fn new_whale_fires_once_then_becomes_known() {
    let mut store = quiet_store(6);
    let r = report(&[withdraw_tx("0xwhale", "2026-06-08", 2_000_000.0)]);
    let devs = detect_and_update(&r, &mut store);
    assert!(
        devs.iter().any(|d| d.kind == "new_whale" && d.subject == "0xwhale"),
        "first-seen $2M wallet fires"
    );
    // Second run: the wallet is known — no repeat alert.
    let r2 = report(&[withdraw_tx("0xwhale", "2026-06-09", 2_000_000.0)]);
    let devs2 = detect_and_update(&r2, &mut store);
    assert!(
        !devs2.iter().any(|d| d.kind == "new_whale"),
        "known wallet must not re-fire"
    );
}

#[test]
fn failed_liq_rule_is_absolute_and_recorded() {
    let mut store = quiet_store(6);
    let mut txs = vec![withdraw_tx("0xw1", "2026-06-08", 500.0)];
    for i in 0..3 {
        let mut t = withdraw_tx("0xbot", "2026-06-08", 0.0);
        t.tx_hash = format!("0xf{i}");
        t.reverted = true;
        t.net_usd = None;
        t.morpho_actions.clear();
        t.tx_selector = "0xd8eabcb8".to_string();
        t.reverted_market_id = Some(M1.to_string());
        txs.push(t);
    }
    let r = report(&txs);
    let devs = detect_and_update(&r, &mut store);
    let f = devs
        .iter()
        .find(|d| d.kind == "failed_liquidations")
        .expect("3 failures fire the absolute rule");
    assert_eq!(f.severity, "high");
    assert!(store.series.contains_key("protocol:failed_liqs"));
}

#[test]
fn store_round_trips_json() {
    let mut store = quiet_store(6);
    store.known_wallets.insert("0xabc".into());
    let path = std::env::temp_dir().join("paralens-baseline-test.json");
    store.save_json(&path).unwrap();
    let loaded = BaselineStore::load_json(&path).unwrap();
    assert_eq!(loaded.series.len(), store.series.len());
    assert!(loaded.known_wallets.contains("0xabc"));
    let _ = std::fs::remove_file(path);
}
