//! Morpho action extraction — hermetic proof over committed corpus fixtures.
//!
//! Replays the real `lending/morpho_*` fixtures through the full engine (offline,
//! `FixtureProvider`, no RPC) and asserts the typed Morpho projection: every
//! transaction resolves to a **market**, parties decode, and — the wedge fix —
//! actions **embedded inside `Batch` transactions** (including a liquidation)
//! surface as countable, market-attributed facts.
//!
//! Run: `cargo test -p paralens-core --test morpho_actions`

use std::path::{Path, PathBuf};

use alloy_primitives::{B256, U256};
use paralens_txn::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens_txn::morpho::{lending_legs, MorphoAction};
use paralens_txn::registry::load_embedded_ethereum_registry;
use paralens_txn::{ChainId, FixtureProvider};

fn fixture(dir: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus")
        .join("lending")
        .join(dir)
}

async fn analyze(dir: &str) -> TransactionAnalysis {
    #[derive(serde::Deserialize)]
    struct Spec {
        tx_hash: String,
    }
    let dir = fixture(dir);
    let spec: Spec =
        serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let tx_hash: B256 = spec.tx_hash.parse().unwrap();
    let provider = FixtureProvider::new(dir, ChainId::Ethereum);
    let registry = load_embedded_ethereum_registry().unwrap();
    analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id: ChainId::Ethereum,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: None,
            price_snapshot: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn borrow_resolves_market_and_parties() {
    let a = analyze("morpho_borrow").await;
    assert_eq!(a.morpho_actions.len(), 1);
    let act = &a.morpho_actions[0];
    assert_eq!(act.action, MorphoAction::Borrow);
    assert_eq!(
        format!("{:#x}", act.market_id),
        "0x3a85e619751152991742810df6ec69ce473daef99e28a64ab2340d7b7ccfee49"
    );
    // 4000 USDC at 6 decimals.
    assert_eq!(act.assets, U256::from(4_000_000_000u64));
    assert!(act.caller.is_some() && act.on_behalf.is_some() && act.receiver.is_some());
    assert_eq!(act.caller, act.on_behalf, "self-borrow: caller == onBehalf");
}

#[tokio::test]
async fn withdraw_and_repay_decode() {
    let w = analyze("morpho_withdraw").await;
    assert!(
        w.morpho_actions
            .iter()
            .any(|a| a.action == MorphoAction::Withdraw),
        "withdraw action must decode, got {:?}",
        w.morpho_actions
    );
    let r = analyze("morpho_repay").await;
    assert!(
        r.morpho_actions
            .iter()
            .any(|a| a.action == MorphoAction::Repay),
        "repay action must decode, got {:?}",
        r.morpho_actions
    );
}

/// THE wedge fixture: a liquidation whose top-level intent is `Batch`. Counted
/// by category it is invisible ("Liquidation 0%"); the typed projection must
/// surface it with market, liquidator, borrower, repaid and seized amounts.
#[tokio::test]
async fn liquidation_inside_batch_surfaces() {
    let a = analyze("morpho_liquidate_in_batch").await;
    assert_eq!(
        format!("{:?}", a.intent_composition.projected_intent.kind),
        "Batch",
        "top-level intent is Batch — that's the point"
    );
    let liq = a
        .morpho_actions
        .iter()
        .find(|x| x.action == MorphoAction::Liquidate)
        .expect("Liquidate action must surface from inside the batch");
    assert!(liq.caller.is_some(), "liquidator decoded");
    assert!(liq.borrower.is_some(), "borrower decoded");
    assert!(liq.assets > U256::ZERO, "repaid assets");
    assert!(
        liq.seized_assets.unwrap_or_default() > U256::ZERO,
        "seized collateral"
    );
    assert_eq!(
        liq.bad_debt_assets,
        Some(U256::ZERO),
        "no bad debt in this tx"
    );

    // And the leg join makes it countable for forensics: a Liquidate leg with a
    // market id exists even though the top-level intent is Batch.
    let legs = lending_legs(&a.l4.motifs, &a.morpho_actions, None, 1, None);
    let liq_leg = legs
        .iter()
        .find(|l| l.action == Some(MorphoAction::Liquidate))
        .expect("liquidation leg");
    assert!(liq_leg.market_id.is_some(), "leg is market-attributed");
}

#[tokio::test]
async fn supply_surfaces_as_lending_deposit() {
    let a = analyze("morpho_batch_supply").await;
    // A single Morpho Supply (deposit + its same-actor funding transfer) is a
    // LendingDeposit, not a Batch: Morpho's asset-less Supply event now binds the
    // deposit actor from onBehalf, so the same-actor deposit rule stitches in the
    // funding transfer instead of degrading to a generic batch.
    assert_eq!(
        format!("{:?}", a.intent_composition.projected_intent.kind),
        "LendingDeposit"
    );
    let supply = a
        .morpho_actions
        .iter()
        .find(|x| x.action == MorphoAction::Supply)
        .expect("Supply action must surface");
    assert!(supply.assets > U256::ZERO);
}

/// MetaMorpho deposit: the vault — not the depositor — is the Blue position
/// owner. `on_behalf == steakUSDC` is the fact that makes allocator-rotation
/// intelligence possible at the protocol grain.
#[tokio::test]
async fn metamorpho_deposit_attributes_position_to_the_vault() {
    let a = analyze("metamorpho_deposit").await;
    let supply = a
        .morpho_actions
        .iter()
        .find(|x| x.action == MorphoAction::Supply)
        .expect("vault Supply surfaces");
    assert_eq!(
        format!("{:#x}", supply.on_behalf.expect("on_behalf decoded")),
        "0xbeef01735c132ada46aa9aa4c54623caa92a64cb",
        "position owner is the steakUSDC vault"
    );
}
