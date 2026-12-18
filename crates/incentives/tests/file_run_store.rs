//! File-backed run store: listing, and the ordering signal a listing carries.

use std::collections::BTreeMap;

use paralens_incentives::campaign::window::{AnalysisWindow, Finality};
use paralens_incentives::economics::equity::AccountScope;
use paralens_incentives::report::artifact::{
    CampaignReport, CampaignSummary, CohortSections, Coverage, RunPins, ADAPTER_VERSION,
    METRIC_VERSION,
};
use paralens_incentives::store::{file::FileRunStore, RunStore};

/// Two runs of one campaign that differ only in an input snapshot — the shape
/// reruns actually take, since a fresh Merkl fetch archives a fresh body.
fn report(snapshot: &str, recipients: usize) -> CampaignReport {
    let pins = RunPins {
        campaign_id: "0xcamp".into(),
        compute_chain_id: 1,
        distribution_chain_id: 1,
        window: AnalysisWindow::clamp(1_000, 2_000, Some(2_000)),
        metric_version: METRIC_VERSION,
        adapter_version: ADAPTER_VERSION,
        merkl_snapshots: vec![snapshot.to_string()],
        state_blocks: vec![100, 200],
        params_digest: "blake3:params".into(),
    };
    let campaign = CampaignSummary {
        campaign_id: "0xcamp".into(),
        opportunity_id: "op".into(),
        kind: "EULER".into(),
        name: "Supply HYBOND".into(),
        advertised_apr: Some("42.3".into()),
        native_apr: None,
        reward_token: Some("HYBOND".into()),
        finality: Finality::Final,
        eligibility_gated: false,
        forwarding_enabled: false,
    };
    let coverage = Coverage {
        recipients_total: recipients,
        recipients_measured: 0,
        reward_share_measured: "0".into(),
        scope: AccountScope::WholeAccount,
    };
    CampaignReport::seal(
        pins,
        campaign,
        BTreeMap::new(),
        coverage,
        CohortSections::default(),
        Vec::new(),
        Vec::new(),
    )
    .expect("seal")
}

#[tokio::test]
async fn listing_orders_reruns_by_write_time_not_by_pinned_inputs() {
    // The bug this pins: reruns of one campaign over one window share their
    // window, metric/adapter versions and sampled blocks exactly. Ordering a
    // listing on any of those is ordering on a tie, so "the latest run" came
    // back arbitrary — and on live Euler data it returned a superseded run,
    // still carrying pre-deduplication concentration and a cost figure the
    // engine had since learned to refuse.
    //
    // Write time is the only signal that distinguishes them, and it belongs to
    // the store: a run id is a content id of the pins, and says nothing about
    // when the run happened.
    let dir = std::env::temp_dir().join(format!("paralens-runstore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = FileRunStore::open(&dir).expect("open store");

    let superseded = report("blake3:first", 12);
    let current = report("blake3:second", 3);
    assert_ne!(
        superseded.run_id, current.run_id,
        "differing inputs must produce differing run ids, or this test proves nothing"
    );

    store.put_run(&superseded).await.expect("put superseded");
    // The filesystem reports whole seconds, so a rerun written inside the same
    // second is genuinely indistinguishable by write time. Separate them.
    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
    store.put_run(&current).await.expect("put current");

    let listed = store.list_runs().await.expect("list");
    assert_eq!(listed.len(), 2);

    for run in &listed {
        assert!(
            run.stored_at.is_some(),
            "the file backend can report a write time and must carry it into the listing"
        );
    }

    let newest = listed
        .iter()
        .max_by_key(|run| run.stored_at)
        .expect("a newest run");
    assert_eq!(
        newest.run_id, current.run_id,
        "the most recently written run must be the one a caller sees as latest"
    );
    assert_eq!(newest.coverage.recipients_total, 3);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_summary_preserves_the_bound_and_refusals_of_its_run() {
    // I8 in the listing: a run projected for a list view must not shed the
    // qualifiers that say how much its numbers can bear. A list that showed a
    // cost without its bound would be asserting precision the run refused.
    let dir = std::env::temp_dir().join(format!("paralens-runstore-b-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = FileRunStore::open(&dir).expect("open store");

    let mut run = report("blake3:only", 5);
    run.refusals
        .push(paralens_incentives::refusal::Refusal::new(
            paralens_incentives::refusal::RefusalReason::InsufficientCoverage,
            None,
            "measured recipients hold too small a share",
        ));
    let run = CampaignReport::seal(
        run.pins.clone(),
        run.campaign.clone(),
        run.metrics.clone(),
        run.coverage.clone(),
        CohortSections::default(),
        run.recipients.clone(),
        run.refusals.clone(),
    )
    .expect("reseal");
    store.put_run(&run).await.expect("put");

    let listed = store.list_runs().await.expect("list");
    let summary = listed.first().expect("one run");
    assert_eq!(summary.refusal_count, 1);
    assert_eq!(
        summary.refusal_reasons,
        vec![paralens_incentives::refusal::RefusalReason::InsufficientCoverage],
        "a list view must be able to say why a metric is missing without loading the run"
    );
    assert_eq!(summary.output_hash, run.output_hash);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn programs_round_trip_replace_in_place_and_delete() {
    use paralens_incentives::program::Program;
    use paralens_incentives::store::ProgramStore;

    let dir = std::env::temp_dir().join(format!("paralens-programs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = FileRunStore::open(&dir).expect("open store");

    let (mut ethena, key) =
        Program::create("ethena", "Ethena", vec!["op-2".into(), "op-1".into()]).expect("create");
    let (aave, _) = Program::create("aave", "Aave", vec!["op-3".into()]).expect("create");
    store.put_program(&ethena).await.expect("put");
    store.put_program(&aave).await.expect("put");

    let loaded = store
        .load_program("ethena")
        .await
        .expect("load")
        .expect("present");
    assert!(loaded.accepts(&key));
    assert_eq!(loaded.opportunity_ids, vec!["op-1", "op-2"]);

    // A rotated key replaces the stored program; the old key stops working.
    let rotated = ethena.rotate_key().expect("rotate");
    store.put_program(&ethena).await.expect("replace");
    let loaded = store
        .load_program("ethena")
        .await
        .expect("load")
        .expect("present");
    assert!(loaded.accepts(&rotated) && !loaded.accepts(&key));

    let slugs: Vec<String> = store
        .list_programs()
        .await
        .expect("list")
        .into_iter()
        .map(|program| program.slug)
        .collect();
    assert_eq!(slugs, vec!["aave", "ethena"]);

    // A slug that could not be a program — or could escape the prefix — names
    // nothing rather than erroring or reading elsewhere.
    assert_eq!(store.load_program("../runs/x").await.expect("load"), None);
    assert_eq!(store.load_program("nope").await.expect("load"), None);

    store.delete_program("ethena").await.expect("delete");
    store.delete_program("ethena").await.expect("idempotent");
    assert_eq!(store.load_program("ethena").await.expect("load"), None);

    let _ = std::fs::remove_dir_all(&dir);
}
