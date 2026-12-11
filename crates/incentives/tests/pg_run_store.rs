//! Postgres run store — opt-in, needs a disposable database.
//!
//! Ignored by default so `cargo test --workspace` and CI stay database-free,
//! matching `crates/wallet/tests/pg_position_store.rs`.
//!
//! Run with: `DATABASE_URL=postgres://… cargo test -p paralens-incentives -- --ignored`

use std::collections::BTreeMap;

use paralens_incentives::campaign::window::{AnalysisWindow, Finality};
use paralens_incentives::economics::equity::AccountScope;
use paralens_incentives::report::artifact::{
    CampaignReport, CampaignSummary, CohortSections, Coverage, RunPins, ADAPTER_VERSION,
    METRIC_VERSION,
};
use paralens_incentives::seal::Sealed;
use paralens_incentives::store::pg::PgRunStore;
use paralens_incentives::store::RunStore;

fn sample_report(campaign_id: &str) -> CampaignReport {
    CampaignReport::seal(
        RunPins {
            campaign_id: campaign_id.to_string(),
            compute_chain_id: 1,
            distribution_chain_id: 1,
            window: AnalysisWindow::clamp(1_000, 2_000, Some(2_000)),
            metric_version: METRIC_VERSION,
            adapter_version: ADAPTER_VERSION,
            merkl_snapshots: vec!["blake3:a".into()],
            state_blocks: vec![100],
            params_digest: "blake3:p".into(),
        },
        CampaignSummary {
            campaign_id: campaign_id.to_string(),
            opportunity_id: "op".into(),
            kind: "AAVE_SUPPLY".into(),
            name: "test campaign".into(),
            advertised_apr: Some("4.75".into()),
            native_apr: None,
            reward_token: None,
            finality: Finality::Final,
            eligibility_gated: false,
            forwarding_enabled: false,
        },
        BTreeMap::new(),
        Coverage {
            recipients_total: 0,
            recipients_measured: 0,
            reward_share_measured: "0".into(),
            scope: AccountScope::WholeAccount,
        },
        CohortSections::default(),
        Vec::new(),
        Vec::new(),
    )
    .expect("seal")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires DATABASE_URL and a disposable Postgres database"]
async fn pg_run_store_round_trips_a_report() {
    let store = PgRunStore::from_env()
        .await
        .expect("connect")
        .expect("DATABASE_URL required");

    let report = sample_report("0xround-trip");
    store.put_run(&report).await.expect("put");

    let loaded = store
        .load_run(&report.run_id)
        .await
        .expect("load")
        .expect("run present");
    assert_eq!(loaded, report);
    assert!(loaded.verify_hash().expect("verify"));

    // Idempotent: writing the same run twice replaces rather than duplicating,
    // which is what a replay does.
    store.put_run(&report).await.expect("put again");
    assert_eq!(
        store.load_run(&report.run_id).await.expect("load"),
        Some(report)
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires DATABASE_URL and a disposable Postgres database"]
async fn incentives_migrations_do_not_disturb_the_wallet_layer() {
    // The regression this guards: `sqlx` defaults every crate's migrations to
    // one shared `_sqlx_migrations` table, and validates that every applied row
    // resolves to a migration it knows about (`ignore_missing` is false). If
    // this crate wrote its versions there, the wallet layer's next
    // `Persistence::from_env()` would fail with `VersionMissing` — a break in a
    // crate this change never touches. A separate table is what prevents it.
    let incentives = PgRunStore::from_env()
        .await
        .expect("incentives migrate")
        .expect("DATABASE_URL required");
    drop(incentives);

    let wallet = paralens_wallet::persistence::Persistence::from_env()
        .await
        .expect("wallet migrations must still succeed after incentives migrated");
    assert!(wallet.is_some(), "DATABASE_URL required");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires DATABASE_URL and a disposable Postgres database"]
async fn pg_program_store_round_trips_and_replaces_in_place() {
    use paralens_incentives::program::Program;
    use paralens_incentives::store::ProgramStore;

    let store = PgRunStore::from_env()
        .await
        .expect("connect")
        .expect("DATABASE_URL required");

    let (mut program, key) =
        Program::create("pg-roundtrip", "Round trip", vec!["op-1".to_string()]).expect("create");
    store.put_program(&program).await.expect("put");
    let loaded = store
        .load_program("pg-roundtrip")
        .await
        .expect("load")
        .expect("present");
    assert!(loaded.accepts(&key));

    let rotated = program.rotate_key().expect("rotate");
    store.put_program(&program).await.expect("replace");
    let loaded = store
        .load_program("pg-roundtrip")
        .await
        .expect("load")
        .expect("present");
    assert!(loaded.accepts(&rotated) && !loaded.accepts(&key));

    store.delete_program("pg-roundtrip").await.expect("delete");
    assert_eq!(
        store.load_program("pg-roundtrip").await.expect("load"),
        None
    );
}
