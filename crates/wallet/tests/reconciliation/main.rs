//! Hermetic reconciliation gate.
//!
//! Exercises the drift detector and cause-classification with synthetic computed
//! balances against a map-backed [`FixtureBalanceTruth`] — zero RPC, runs in CI.
//! It proves the harness's logic: exact matches stay green, and each kind of
//! mismatch is attributed to the concrete engine gap it implies. The online
//! reconciliation of real wallets against an archive node lives in the `reconcile`
//! bin; this gate keeps the detector itself honest.
//!
//! Run: `cargo test --test reconciliation`

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use alloy_primitives::{Address, B256, U256};
use paralens_txn::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens_txn::l2_ledger::asset_lane_id;
use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::reconstruction::AssetId;
use paralens_txn::registry::RegistryResolverImpl;
use paralens_txn::{ChainId, FixtureProvider};
use paralens_wallet::position_accounting::ReplayRecord;
use paralens_wallet::reconciliation::{
    fifo_policy, lane_asset_map, reconcile, replay_computed_balances, DriftCause,
    FixtureBalanceTruth, NullTokenClass, TokenClass,
};

const CHAIN: u64 = 1;

fn addr(b: u8) -> Address {
    Address::from([b; 20])
}

/// Stub registry: membership sets decide a token's class.
#[derive(Default)]
struct StubClass {
    rebasing: BTreeSet<Address>,
    fot: BTreeSet<Address>,
    receipt: BTreeSet<Address>,
}

impl TokenClass for StubClass {
    fn is_rebasing(&self, t: Address) -> bool {
        self.rebasing.contains(&t)
    }
    fn is_fee_on_transfer(&self, t: Address) -> bool {
        self.fot.contains(&t)
    }
    fn is_receipt_or_lp(&self, t: Address) -> bool {
        self.receipt.contains(&t)
    }
}

fn lane(asset: &AssetId) -> LaneId {
    asset_lane_id(CHAIN, asset)
}

#[tokio::test]
async fn exact_match_reconciles_green() {
    let subject = addr(0x11);
    let token = addr(0x22);
    let asset = AssetId::Erc20(token);

    let mut computed = BTreeMap::new();
    computed.insert(lane(&asset), U256::from(1000u64));
    let mut lane_assets = BTreeMap::new();
    lane_assets.insert(lane(&asset), asset);

    let mut truth = FixtureBalanceTruth::new();
    truth.set_erc20(token, subject, 100, U256::from(1000u64));

    let drifts = reconcile(
        subject,
        100,
        &computed,
        &lane_assets,
        &truth,
        &StubClass::default(),
        U256::ZERO,
    )
    .await
    .unwrap();
    assert!(drifts.is_empty(), "exact match must not drift");
}

#[tokio::test]
async fn native_eth_mismatch_is_untraced_eth() {
    let subject = addr(0x11);
    let asset = AssetId::NativeEth;
    let mut computed = BTreeMap::new();
    computed.insert(lane(&asset), U256::from(5u64));
    let mut lane_assets = BTreeMap::new();
    lane_assets.insert(lane(&asset), asset);

    // On-chain holds more ETH than computed → an un-traced inflow.
    let mut truth = FixtureBalanceTruth::new();
    truth.set_native(subject, 100, U256::from(9u64));

    let drifts = reconcile(
        subject,
        100,
        &computed,
        &lane_assets,
        &truth,
        &StubClass::default(),
        U256::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(drifts.len(), 1);
    assert_eq!(drifts[0].cause, DriftCause::UntracedNativeEth);
    assert_eq!(drifts[0].diff, U256::from(4u64));
    assert!(drifts[0].native);
}

#[tokio::test]
async fn rebasing_undercount_is_rebase_suspected() {
    let subject = addr(0x11);
    let token = addr(0x5e); // pretend stETH
    let asset = AssetId::Erc20(token);
    let mut computed = BTreeMap::new();
    computed.insert(lane(&asset), U256::from(1000u64)); // transfers say 1000
    let mut lane_assets = BTreeMap::new();
    lane_assets.insert(lane(&asset), asset);

    let mut truth = FixtureBalanceTruth::new();
    truth.set_erc20(token, subject, 100, U256::from(1005u64)); // rebase grew it

    let mut class = StubClass::default();
    class.rebasing.insert(token);

    let drifts = reconcile(
        subject,
        100,
        &computed,
        &lane_assets,
        &truth,
        &class,
        U256::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(drifts.len(), 1);
    assert_eq!(drifts[0].cause, DriftCause::RebaseSuspected);
}

#[tokio::test]
async fn receipt_token_drift_flags_unmodeled_adapter() {
    let subject = addr(0x11);
    let token = addr(0x4c); // pretend an LP/receipt token
    let asset = AssetId::Erc20(token);
    let mut computed = BTreeMap::new();
    computed.insert(lane(&asset), U256::from(0u64));
    let mut lane_assets = BTreeMap::new();
    lane_assets.insert(lane(&asset), asset);

    let mut truth = FixtureBalanceTruth::new();
    truth.set_erc20(token, subject, 100, U256::from(42u64));

    let mut class = StubClass::default();
    class.receipt.insert(token);

    let drifts = reconcile(
        subject,
        100,
        &computed,
        &lane_assets,
        &truth,
        &class,
        U256::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(drifts[0].cause, DriftCause::UnmodeledReceiptOrLp);
}

#[tokio::test]
async fn epsilon_tolerates_dust() {
    let subject = addr(0x11);
    let token = addr(0x22);
    let asset = AssetId::Erc20(token);
    let mut computed = BTreeMap::new();
    computed.insert(lane(&asset), U256::from(1000u64));
    let mut lane_assets = BTreeMap::new();
    lane_assets.insert(lane(&asset), asset);

    let mut truth = FixtureBalanceTruth::new();
    truth.set_erc20(token, subject, 100, U256::from(1002u64)); // 2 wei off

    let drifts = reconcile(
        subject,
        100,
        &computed,
        &lane_assets,
        &truth,
        &StubClass::default(),
        U256::from(5u64), // tolerate up to 5
    )
    .await
    .unwrap();
    assert!(drifts.is_empty(), "dust within epsilon must not drift");
}

// ── Integration: real engine replay over a committed corpus fixture ──────────

fn ethereum_registry() -> RegistryResolverImpl {
    paralens_txn::registry::load_embedded_ethereum_registry().expect("load registry")
}

async fn analyze(dir: &Path) -> TransactionAnalysis {
    #[derive(serde::Deserialize)]
    struct Spec {
        tx_hash: String,
    }
    let spec: Spec =
        serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let tx_hash: B256 = spec.tx_hash.parse().unwrap();
    let provider = FixtureProvider::new(dir.to_path_buf(), ChainId::Ethereum);
    let registry = ethereum_registry();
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

fn first_fixture() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("txn")
        .join("tests")
        .join("corpus");
    let mut dirs = Vec::new();
    let mut stack = vec![root];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut has = false;
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().and_then(|n| n.to_str()) == Some("expected.json") {
                has = true;
            }
        }
        if has {
            dirs.push(d);
        }
    }
    dirs.sort();
    dirs.into_iter()
        .next()
        .expect("at least one corpus fixture")
}

/// End-to-end over the real engine: analyze a committed fixture, replay its
/// outcome through position-accounting, and confirm (a) every computed lane
/// resolves to a known asset (no silent skips — a real correctness property),
/// (b) reconciliation is green when truth matches the computed balance, and
/// (c) tampering the truth produces a drift. This exercises the actual replay +
/// lane-resolution + drift path, not just the synthetic detector.
#[tokio::test]
async fn fixture_replays_and_reconciles_against_matching_truth() {
    let dir = first_fixture();
    let analysis = analyze(&dir).await;
    let subject = analysis
        .economic
        .subject
        .unwrap_or(analysis.evidence.tx.from);

    let lane_assets = lane_asset_map(CHAIN, &analysis.evidence);
    let record = ReplayRecord {
        chain_id: CHAIN,
        block_number: analysis.reconstruction.block_number,
        block_hash: B256::ZERO,
        tx_index: 0,
        report_hash: format!("{:#x}", analysis.evidence.tx.hash),
        outcome: analysis.economic.clone(),
    };
    let block = analysis.reconstruction.block_number;

    let computed =
        replay_computed_balances(subject, CHAIN, vec![record.clone()], &fifo_policy()).unwrap();

    // (a) Every computed lane must resolve to an AssetId — otherwise reconcile
    // would silently skip it and we'd "reconcile" a wallet we can't actually check.
    for lane in computed.keys() {
        assert!(
            lane_assets.contains_key(lane),
            "computed lane {lane:?} did not resolve to an asset"
        );
    }

    // (b) Truth that matches the computed balances → zero drift.
    let mut truth = FixtureBalanceTruth::new();
    for (lane, bal) in &computed {
        match lane_assets.get(lane).unwrap() {
            AssetId::NativeEth => truth.set_native(subject, block, *bal),
            AssetId::Erc20(token) => truth.set_erc20(*token, subject, block, *bal),
            _ => {}
        }
    }
    let drifts = reconcile(
        subject,
        block,
        &computed,
        &lane_assets,
        &truth,
        &NullTokenClass,
        U256::ZERO,
    )
    .await
    .unwrap();
    assert!(
        drifts.is_empty(),
        "matching truth must reconcile green, got {drifts:?}"
    );

    // (c) Tamper one fungible asset's truth → exactly that asset drifts.
    if let Some((lane, bal)) = computed.iter().find(|(l, _)| {
        matches!(
            lane_assets.get(*l),
            Some(AssetId::NativeEth) | Some(AssetId::Erc20(_))
        )
    }) {
        let mut tampered = truth.clone();
        let bumped = *bal + U256::from(1_000u64);
        match lane_assets.get(lane).unwrap() {
            AssetId::NativeEth => tampered.set_native(subject, block, bumped),
            AssetId::Erc20(token) => tampered.set_erc20(*token, subject, block, bumped),
            _ => {}
        }
        let drifts = reconcile(
            subject,
            block,
            &computed,
            &lane_assets,
            &tampered,
            &NullTokenClass,
            U256::ZERO,
        )
        .await
        .unwrap();
        assert_eq!(
            drifts.len(),
            1,
            "tampering one asset should drift exactly one"
        );
        assert_eq!(drifts[0].diff, U256::from(1_000u64));
    }
}

#[tokio::test]
async fn drifts_rank_by_magnitude() {
    let subject = addr(0x11);
    let big = AssetId::Erc20(addr(0xaa));
    let small = AssetId::Erc20(addr(0xbb));
    let mut computed = BTreeMap::new();
    computed.insert(lane(&big), U256::from(0u64));
    computed.insert(lane(&small), U256::from(0u64));
    let mut lane_assets = BTreeMap::new();
    lane_assets.insert(lane(&big), big);
    lane_assets.insert(lane(&small), small);

    let mut truth = FixtureBalanceTruth::new();
    if let AssetId::Erc20(t) = big {
        truth.set_erc20(t, subject, 100, U256::from(1_000_000u64));
    }
    if let AssetId::Erc20(t) = small {
        truth.set_erc20(t, subject, 100, U256::from(5u64));
    }

    let drifts = reconcile(
        subject,
        100,
        &computed,
        &lane_assets,
        &truth,
        &StubClass::default(),
        U256::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(drifts.len(), 2);
    assert!(drifts[0].diff > drifts[1].diff, "largest drift ranks first");
}
