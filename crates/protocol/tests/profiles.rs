//! Per-wallet behavioral profiles — hermetic. The core properties: archetypes
//! are evidence-backed and never certain, episodes follow the block-gap rule,
//! market rotation is USD-ranked, and every profile carries its caveats.

use paralens::morpho::MorphoAction;
use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{
    build_wallet_profiles, ProtocolDefinition, ProtocolTx, TxMorphoAction, WalletProfile,
};

const M1: &str = "0xmarket_one";
const M2: &str = "0xmarket_two";

#[allow(clippy::too_many_arguments)]
fn tx(
    signer: &str,
    block: u64,
    date: &str,
    intent: &str,
    action: MorphoAction,
    market: &str,
    usd: Option<f64>,
    reverted: bool,
) -> ProtocolTx {
    ProtocolTx {
        tx_hash: format!("0x{signer}{block}{intent}{market}"),
        block,
        date: date.to_string(),
        signer: signer.to_string(),
        actor: signer.to_string(),
        intent: intent.to_string(),
        intent_label: String::new(),
        reverted,
        net_usd: usd,
        realized_pnl_usd: None,
        tx_to: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        scoped_address: "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb".to_string(),
        protocols: vec!["morpho_blue".to_string()],
        contracts_called: Vec::new(),
        tokens_in: Vec::new(),
        tokens_out: Vec::new(),
        behavioral_tags: vec!["lending".to_string()],
        morpho_actions: if reverted {
            Vec::new()
        } else {
            vec![TxMorphoAction {
                market_id: market.to_string(),
                action,
                on_behalf: Some(signer.to_string()),
                counterparty: (action == MorphoAction::Liquidate)
                    .then(|| "0xborrower".to_string()),
            }]
        },
        tx_selector: if reverted { "0xd8eabcb8" } else { "0x5c2bea49" }.to_string(),
        reverted_market_id: reverted.then(|| market.to_string()),
        batch_legs: Vec::new(),
    }
}

fn profiles_for(txs: &[ProtocolTx], wallets: &[&str]) -> Vec<WalletProfile> {
    let reg = load_embedded_ethereum_registry().unwrap();
    let def = ProtocolDefinition::morpho(&reg);
    let wallets: Vec<String> = wallets.iter().map(|w| (*w).to_string()).collect();
    build_wallet_profiles(txs, &def, &wallets, &|_| None, 38.6)
}

#[test]
fn liquidator_profiles_as_liquidation_searcher_with_evidence() {
    // 4 liquidations across 3 markets, 2 failed attempts, one-tx-per-block.
    let mut txs = vec![
        tx("0xbot", 100, "2026-06-01", "Liquidate", MorphoAction::Liquidate, M1, Some(5_000.0), false),
        tx("0xbot", 210, "2026-06-01", "Liquidate", MorphoAction::Liquidate, M2, Some(3_000.0), false),
        tx("0xbot", 320, "2026-06-02", "Liquidate", MorphoAction::Liquidate, "0xmarket_three", Some(2_000.0), false),
        tx("0xbot", 430, "2026-06-02", "Liquidate", MorphoAction::Liquidate, M1, Some(1_000.0), false),
    ];
    txs.push(tx("0xbot", 540, "2026-06-03", "Reverted", MorphoAction::Liquidate, M1, None, true));
    txs.push(tx("0xbot", 650, "2026-06-03", "Reverted", MorphoAction::Liquidate, M1, None, true));

    let profiles = profiles_for(&txs, &["0xbot"]);
    assert_eq!(profiles.len(), 1);
    let p = &profiles[0];
    assert_eq!(p.cohort.as_str(), "liquidator_bot");
    let a = p.archetype.as_ref().expect("archetype scored");
    assert_eq!(a.archetype, "Liquidation Searcher");
    assert!(a.confidence_pct <= 90, "capped: {}", a.confidence_pct);
    assert!(!a.evidence.is_empty(), "evidence mandatory");
    assert!(
        a.evidence.iter().any(|e| e.contains("liquidation")),
        "evidence names the business: {:?}",
        a.evidence
    );
    assert_eq!(p.reverted_count, 2);
}

#[test]
fn market_rotation_ranks_by_attributed_usd_and_counts_directions() {
    let txs = vec![
        // M1: $10K in, $2K out → |net| 8K.
        tx("0xw", 100, "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(10_000.0), false),
        tx("0xw", 200, "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M1, Some(2_000.0), false),
        // M2: $50K in → |net| 50K, must rank first.
        tx("0xw", 300, "2026-06-03", "Lending deposit", MorphoAction::Supply, M2, Some(50_000.0), false),
    ];
    let profiles = profiles_for(&txs, &["0xw"]);
    let p = &profiles[0];
    assert_eq!(p.markets_touched, 2);
    assert_eq!(p.market_rotation[0].market_id, M2);
    assert!((p.market_rotation[0].net_usd.unwrap() - 50_000.0).abs() < 1.0);
    let m1 = &p.market_rotation[1];
    assert_eq!(m1.supplies, 1);
    assert_eq!(m1.withdraws, 1);
    assert_eq!(m1.first_date, "2026-06-01");
    assert_eq!(m1.last_date, "2026-06-02");
    assert!((m1.net_usd.unwrap() - 8_000.0).abs() < 1.0);
}

#[test]
fn episodes_follow_the_block_gap_rule() {
    // Blocks 100,105,112 = one episode (gaps ≤12); 300 alone; 400,406 = another.
    let txs = vec![
        tx("0xw", 100, "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(100.0), false),
        tx("0xw", 105, "2026-06-01", "Borrow", MorphoAction::Borrow, M1, Some(100.0), false),
        tx("0xw", 112, "2026-06-01", "Repay", MorphoAction::Repay, M1, Some(100.0), false),
        tx("0xw", 300, "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(100.0), false),
        tx("0xw", 400, "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M1, Some(100.0), false),
        tx("0xw", 406, "2026-06-02", "Lending withdraw", MorphoAction::Withdraw, M1, Some(100.0), false),
    ];
    let profiles = profiles_for(&txs, &["0xw"]);
    let p = &profiles[0];
    assert_eq!(p.episodes, 2, "two multi-tx bursts; the lone tx is not an episode");
    let summary = p.top_episode_summary.as_ref().expect("top episode");
    assert!(summary.contains("3 txs"), "{summary}");
}

#[test]
fn sequences_and_daily_activity_are_ordered() {
    // Borrow → Repay → Borrow appears twice in block order.
    let txs = vec![
        tx("0xw", 100, "2026-06-01", "Borrow", MorphoAction::Borrow, M1, Some(1_000.0), false),
        tx("0xw", 200, "2026-06-01", "Repay", MorphoAction::Repay, M1, Some(1_000.0), false),
        tx("0xw", 300, "2026-06-02", "Borrow", MorphoAction::Borrow, M1, Some(1_000.0), false),
        tx("0xw", 400, "2026-06-02", "Repay", MorphoAction::Repay, M1, Some(1_000.0), false),
        tx("0xw", 500, "2026-06-03", "Borrow", MorphoAction::Borrow, M1, Some(1_000.0), false),
    ];
    let profiles = profiles_for(&txs, &["0xw"]);
    let p = &profiles[0];
    let (seq, count) = &p.top_sequences[0];
    assert_eq!(seq, "Borrow → Repay → Borrow");
    assert_eq!(*count, 2);
    assert_eq!(p.active_days, 3);
    assert_eq!(p.daily_activity.len(), 3);
    assert_eq!(p.daily_activity[0].date, "2026-06-01");
    assert_eq!(p.daily_activity[0].tx_count, 2);
    assert!((p.daily_activity[0].flow_usd - 2_000.0).abs() < 1.0);
}

#[test]
fn caveats_always_present_and_ranking_order_preserved() {
    let txs = vec![
        tx("0xa", 100, "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(100.0), false),
        tx("0xb", 200, "2026-06-01", "Lending deposit", MorphoAction::Supply, M1, Some(200.0), false),
    ];
    // Caller order (the leaderboard ranking) is preserved regardless of flow.
    let profiles = profiles_for(&txs, &["0xb", "0xa"]);
    assert_eq!(profiles[0].wallet, "0xb");
    assert_eq!(profiles[1].wallet, "0xa");
    for p in &profiles {
        assert!(
            p.caveats.iter().any(|c| c.contains("priced")),
            "priced caveat mandatory: {:?}",
            p.caveats
        );
        assert!(
            p.caveats.iter().any(|c| c.contains("protocol-scoped")),
            "scope caveat mandatory"
        );
    }
    // A one-tx retail-ish wallet gets no archetype rather than a guess.
    assert!(profiles[0].archetype.is_none());
}
