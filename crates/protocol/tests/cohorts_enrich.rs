//! Cohort classification + enriched-users — hermetic, one test per rule.
//! Conservatism is the property under test: thin evidence must yield
//! `OneShot`/`Regular`, and nothing is "verified" without a reconcile.

use paralens::morpho::MorphoAction;
use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{
    build_users, classify_cohort, Cohort, ProtocolDefinition, ProtocolTx, TxMorphoAction,
};

const M: [&str; 4] = ["0xm1", "0xm2", "0xm3", "0xm4"];

fn act(market: &str, action: MorphoAction, on_behalf: &str) -> TxMorphoAction {
    TxMorphoAction {
        market_id: market.to_string(),
        action,
        on_behalf: (!on_behalf.is_empty()).then(|| on_behalf.to_string()),
        counterparty: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn tx(
    signer: &str,
    date: &str,
    intent: &str,
    net_usd: Option<f64>,
    reverted: bool,
    selector: &str,
    actions: Vec<TxMorphoAction>,
) -> ProtocolTx {
    ProtocolTx {
        tx_hash: format!("0x{:x}", rand_hash(signer, date, actions.len())),
        block: 100,
        date: date.to_string(),
        signer: signer.to_string(),
        actor: signer.to_string(),
        intent: intent.to_string(),
        intent_label: intent.to_string(),
        reverted,
        net_usd,
        realized_pnl_usd: None,
        tx_to: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        scoped_address: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        protocols: vec!["morpho_blue".to_string()],
        contracts_called: Vec::new(),
        tokens_in: Vec::new(),
        tokens_out: Vec::new(),
        behavioral_tags: Vec::new(),
        morpho_actions: actions,
        tx_selector: selector.to_string(),
        reverted_market_id: None,
        batch_legs: Vec::new(),
    }
}

fn rand_hash(a: &str, b: &str, c: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (a, b, c).hash(&mut h);
    h.finish()
}

fn call(txs: &[ProtocolTx]) -> Cohort {
    let refs: Vec<&ProtocolTx> = txs.iter().collect();
    classify_cohort(&refs).cohort
}

#[test]
fn liquidator_bot_by_liquidations_and_failures() {
    let txs = vec![
        tx("0xbot", "2026-06-01", "Batch / multi-action", None, false, "0x174dea71",
            vec![act(M[0], MorphoAction::Liquidate, "")]),
        tx("0xbot", "2026-06-02", "Reverted", None, true, "0xd8eabcb8", vec![]),
        tx("0xbot", "2026-06-02", "Reverted", None, true, "0xd8eabcb8", vec![]),
    ];
    assert_eq!(call(&txs), Cohort::LiquidatorBot);
}

#[test]
fn revert_prone_needs_count_and_share() {
    let mut txs: Vec<ProtocolTx> = (0..3)
        .map(|i| tx("0xr", &format!("2026-06-0{}", i + 1), "Reverted", None, true, "0xa99aad89", vec![]))
        .collect();
    txs.push(tx("0xr", "2026-06-04", "Lending deposit", Some(10.0), false, "0xa99aad89",
        vec![act(M[0], MorphoAction::Supply, "0xr")]));
    assert_eq!(call(&txs), Cohort::RevertProne);
}

#[test]
fn curator_allocator_rebalances_many_markets() {
    let mut txs = Vec::new();
    for (i, m) in M.iter().enumerate() {
        txs.push(tx("0xc", &format!("2026-06-0{}", i + 1), "Lending deposit", Some(100.0), false, "0xa99aad89",
            vec![act(m, MorphoAction::Supply, "0xc")]));
        txs.push(tx("0xc", &format!("2026-06-0{}", i + 2), "Lending withdraw", Some(50.0), false, "0x5c2bea49",
            vec![act(m, MorphoAction::Withdraw, "0xc")]));
    }
    txs.push(tx("0xc", "2026-06-09", "Lending deposit", Some(10.0), false, "0xa99aad89",
        vec![act(M[0], MorphoAction::Supply, "0xc")]));
    txs.push(tx("0xc", "2026-06-10", "Lending deposit", Some(10.0), false, "0xa99aad89",
        vec![act(M[1], MorphoAction::Supply, "0xc")]));
    assert_eq!(call(&txs), Cohort::CuratorAllocator);
}

#[test]
fn batch_integrator_serves_many_owners() {
    let txs: Vec<ProtocolTx> = (0..4)
        .map(|i| {
            tx("0xi", "2026-06-01", "Batch / multi-action", None, false, "0x174dea71",
                vec![
                    act(M[0], MorphoAction::Supply, &format!("0xowner{i}")),
                    act(M[0], MorphoAction::Borrow, &format!("0xowner{i}")),
                ])
        })
        .collect();
    assert_eq!(call(&txs), Cohort::BatchIntegrator);
}

#[test]
fn whale_supplier_by_priced_flow() {
    let txs = vec![
        tx("0xw", "2026-06-01", "Lending deposit", Some(1_500_000.0), false, "0xa99aad89",
            vec![act(M[0], MorphoAction::Supply, "0xw")]),
        tx("0xw", "2026-06-02", "Lending deposit", Some(100.0), false, "0xa99aad89",
            vec![act(M[0], MorphoAction::Supply, "0xw")]),
        tx("0xw", "2026-06-03", "Lending deposit", Some(100.0), false, "0xa99aad89",
            vec![act(M[0], MorphoAction::Supply, "0xw")]),
    ];
    assert_eq!(call(&txs), Cohort::WhaleSupplier);
}

#[test]
fn serial_borrower_across_days() {
    let txs: Vec<ProtocolTx> = (0..3)
        .map(|i| {
            tx("0xb", &format!("2026-06-0{}", (i % 2) + 1), "Borrow", Some(500.0), false, "0x50d8cd4b",
                vec![act(M[0], MorphoAction::Borrow, "0xb")])
        })
        .collect();
    assert_eq!(call(&txs), Cohort::SerialBorrower);
}

#[test]
fn thin_evidence_stays_conservative() {
    // 1 tx → OneShot, never a confident label.
    let one = vec![tx("0xo", "2026-06-01", "Lending deposit", Some(500.0), false, "0xa99aad89",
        vec![act(M[0], MorphoAction::Supply, "0xo")])];
    assert_eq!(call(&one), Cohort::OneShot);
    // 4 modest supplies → Regular (no dominant pattern), not whale/allocator.
    let modest: Vec<ProtocolTx> = (0..4)
        .map(|i| tx("0xm", &format!("2026-06-0{}", i + 1), "Lending deposit", Some(100.0), false, "0xa99aad89",
            vec![act(M[0], MorphoAction::Supply, "0xm")]))
        .collect();
    assert_eq!(call(&modest), Cohort::Regular);
}

#[test]
fn users_section_histogram_concentration_and_honesty() {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    let mut txs = vec![
        tx("0xw", "2026-06-01", "Lending deposit", Some(1_500_000.0), false, "0xa99aad89",
            vec![act(M[0], MorphoAction::Supply, "0xw")]),
        tx("0xo", "2026-06-01", "Lending deposit", Some(1_000.0), false, "0xa99aad89",
            vec![act(M[0], MorphoAction::Supply, "0xo")]),
    ];
    // A flagged wallet with huge flow must be excluded entirely.
    txs.push(tx("0x3e37f4a10d771ba9de44b6d301410b1bedea65d0", "2026-06-01", "Lending deposit",
        Some(9_000_000.0), false, "0xa99aad89", vec![act(M[0], MorphoAction::Supply, "")]));

    let users = build_users(&txs, &def, 10);
    assert_eq!(users.unique, 2, "flagged wallet excluded from the census");
    assert_eq!(users.cohorts.get("whale_supplier"), Some(&1));
    assert_eq!(users.cohorts.get("one_shot"), Some(&1));
    // Whale holds 1.5M of 1.501M priced flow.
    assert!(users.concentration_top1_pct > 99.0);
    let top = &users.top_wallets[0];
    assert_eq!(top.wallet, "0xw");
    assert_eq!(top.cohort, Cohort::WhaleSupplier);
    // Honesty: nothing is verified or archetyped without the deep upgrade.
    assert_eq!(top.reconcile_status, "unverified");
    assert!(top.archetype.is_none());
    assert!(top.realized_pnl_usd.is_none(), "feed carried no per-tx PnL");
}

#[test]
fn deep_upgrade_applies_reconcile_verdict() {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    let txs = vec![tx("0xw", "2026-06-01", "Lending deposit", Some(100.0), false, "0xa99aad89",
        vec![act(M[0], MorphoAction::Supply, "0xw")])];
    let mut users = build_users(&txs, &def, 1);
    let u = &mut users.top_wallets[0];
    u.apply_reconcile(&[]);
    assert_eq!(u.reconcile_status, "verified");
    assert_eq!(u.drifted_assets, Some(0));
}
