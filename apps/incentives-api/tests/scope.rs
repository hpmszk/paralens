//! Access scoping, end to end through the router.
//!
//! The property: a share key for program A never surfaces anything of program
//! B — through any route, including the ones that were not written with
//! programs in mind. Asserted on raw response bodies, so a new field that
//! leaked an identity would fail here without anyone remembering to test it.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use paralens_incentives::campaign::window::{AnalysisWindow, Finality};
use paralens_incentives::economics::equity::AccountScope;
use paralens_incentives::program::{Audience, Program};
use paralens_incentives::report::artifact::{
    CampaignReport, CampaignSummary, CohortSections, Coverage, MetricRow, RunPins, ADAPTER_VERSION,
    METRIC_VERSION,
};
use paralens_incentives::store::{file::FileRunStore, ProgramStore, RunStore};
use paralens_incentives::trust::{Bound, Lineage};
use paralens_incentives_api::{router, AppState};

const SERVICE_KEY: &str = "service-key-for-tests";

fn report(campaign_id: &str, opportunity_id: &str, name: &str) -> CampaignReport {
    let window = AnalysisWindow::clamp(1_000, 2_000, Some(2_000));
    let mut metrics = BTreeMap::new();
    metrics.insert(
        "annualized_spend_usd".to_string(),
        MetricRow {
            value: "1000".into(),
            bound: Bound::Exact,
            lineage: Lineage::chain_state(1, 100),
        },
    );
    CampaignReport::seal(
        RunPins {
            campaign_id: campaign_id.into(),
            compute_chain_id: 1,
            distribution_chain_id: 1,
            window,
            metric_version: METRIC_VERSION,
            adapter_version: ADAPTER_VERSION,
            merkl_snapshots: vec![format!("blake3:{campaign_id}")],
            state_blocks: vec![100],
            params_digest: "blake3:params".into(),
        },
        CampaignSummary {
            campaign_id: campaign_id.into(),
            opportunity_id: opportunity_id.into(),
            kind: "AAVE_SUPPLY".into(),
            name: name.into(),
            advertised_apr: None,
            native_apr: None,
            reward_token: None,
            finality: Finality::Final,
            eligibility_gated: false,
            forwarding_enabled: false,
        },
        metrics,
        Coverage {
            recipients_total: 1,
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

struct Fixture {
    app: axum::Router,
    a_key: String,
    platform_key: String,
    b_run: String,
    _dir: TempDir,
}

struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("paralens-scope-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Arc::new(FileRunStore::open(&dir).expect("store"));

    let a = report("0xaaaacampaign", "op-alpha", "Alpha Lending");
    let b = report("0xbbbbcampaign", "op-bravo", "Bravo Vault");
    store.put_run(&a).await.expect("put a");
    store.put_run(&b).await.expect("put b");

    let (program_a, a_key) =
        Program::create("alpha", "Alpha", vec!["op-alpha".into()]).expect("program a");
    let (program_b, _) =
        Program::create("bravo", "Bravo", vec!["op-bravo".into()]).expect("program b");
    store.put_program(&program_a).await.expect("put program a");
    store.put_program(&program_b).await.expect("put program b");
    let (mut platform, platform_key) = Program::create(
        "distributor",
        "Distributor",
        vec!["op-alpha".into(), "op-bravo".into()],
    )
    .expect("platform program");
    platform.audience = Audience::Platform;
    store.put_program(&platform).await.expect("put platform");

    Fixture {
        app: router(AppState::new(store, Some(SERVICE_KEY))),
        a_key,
        platform_key,
        b_run: b.run_id,
        _dir: TempDir(dir),
    }
}

async fn get(
    app: &axum::Router,
    path: &str,
    bearer: Option<&str>,
    program: Option<(&str, &str)>,
) -> (StatusCode, String) {
    let mut request = Request::get(path);
    if let Some(key) = bearer {
        request = request.header("authorization", format!("Bearer {key}"));
    }
    if let Some((slug, key)) = program {
        request = request.header("x-program", slug).header("x-share-key", key);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

const LISTING_ROUTES: &[&str] = &[
    "/api/overview",
    "/api/campaigns",
    "/api/runs",
    "/api/cohorts",
    "/api/programs/alpha",
];

#[tokio::test]
async fn a_share_key_never_surfaces_another_programs_runs() {
    let f = fixture("isolation").await;
    let alpha = Some(("alpha", f.a_key.as_str()));

    for route in LISTING_ROUTES {
        let (status, body) = get(&f.app, route, Some(SERVICE_KEY), alpha).await;
        assert_eq!(status, StatusCode::OK, "{route}: {body}");
        for leak in ["0xbbbbcampaign", "Bravo", "op-bravo"] {
            assert!(!body.contains(leak), "{route} leaked {leak}: {body}");
        }
    }

    let (_, runs) = get(&f.app, "/api/runs", Some(SERVICE_KEY), alpha).await;
    assert!(runs.contains("0xaaaacampaign"), "its own runs are visible");

    let b_run = format!("/api/runs/{}", f.b_run);
    for route in [
        b_run.as_str(),
        "/api/campaigns/0xbbbbcampaign/cohorts",
        "/api/programs/bravo",
        "/api/programs",
    ] {
        let (status, body) = get(&f.app, route, Some(SERVICE_KEY), alpha).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{route}: {body}");
    }
}

#[tokio::test]
async fn the_benchmark_counts_other_programs_without_naming_them() {
    let f = fixture("benchmark").await;
    let (_, body) = get(
        &f.app,
        "/api/programs/alpha",
        Some(SERVICE_KEY),
        Some(("alpha", f.a_key.as_str())),
    )
    .await;
    let view: serde_json::Value = serde_json::from_str(&body).expect("json");
    let rows = view["benchmark"]["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 2, "the field includes the other program");
    let hidden = rows
        .iter()
        .find(|row| row["member"] == false)
        .expect("non-member row");
    assert!(hidden["campaign_id"].is_null() && hidden["name"].is_null());
    assert_eq!(view["rollup"]["readings"], 1);
    assert_eq!(view["rollup"]["annualized_spend_usd"]["value"], "1000");
}

#[tokio::test]
async fn a_wrong_key_and_an_unknown_program_are_indistinguishable() {
    let f = fixture("oracle").await;
    let wrong = get(
        &f.app,
        "/api/runs",
        Some(SERVICE_KEY),
        Some(("alpha", "not-the-key")),
    )
    .await;
    let missing = get(
        &f.app,
        "/api/runs",
        Some(SERVICE_KEY),
        Some(("nobody", "whatever")),
    )
    .await;
    let no_key = get(&f.app, "/api/runs", Some(SERVICE_KEY), Some(("alpha", ""))).await;
    assert_eq!(wrong.0, StatusCode::NOT_FOUND);
    assert_eq!(wrong, missing);
    assert_eq!(wrong, no_key);
}

#[tokio::test]
async fn the_service_key_gates_every_api_route_but_not_health() {
    let f = fixture("service").await;
    for route in LISTING_ROUTES.iter().chain(["/api/programs"].iter()) {
        let (status, _) = get(&f.app, route, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{route}");
        let (status, _) = get(&f.app, route, Some("wrong"), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{route}");
    }
    let (status, _) = get(&f.app, "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_operator_sees_every_program_named() {
    let f = fixture("operator").await;
    let (status, body) = get(&f.app, "/api/runs", Some(SERVICE_KEY), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("0xaaaacampaign") && body.contains("0xbbbbcampaign"));

    let (status, body) = get(&f.app, "/api/programs", Some(SERVICE_KEY), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("alpha") && body.contains("bravo"));
    assert!(
        !body.contains("key_hash"),
        "the listing never carries key hashes"
    );

    // The operator previews a program with the field named.
    let (_, body) = get(&f.app, "/api/programs/bravo", Some(SERVICE_KEY), None).await;
    assert!(body.contains("0xaaaacampaign"));
}

/// Every string that would tell a platform reader whose campaign a row is.
const SPONSOR_IDENTITY: &[&str] = &[
    "0xaaaacampaign",
    "0xbbbbcampaign",
    "Alpha Lending",
    "Bravo Vault",
    "op-alpha",
    "op-bravo",
];

#[tokio::test]
async fn a_platform_key_opens_its_view_and_nothing_that_names_a_sponsor() {
    let f = fixture("platform").await;
    let platform = Some(("distributor", f.platform_key.as_str()));

    let (status, body) = get(
        &f.app,
        "/api/programs/distributor/platform",
        Some(SERVICE_KEY),
        platform,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for leak in SPONSOR_IDENTITY {
        assert!(!body.contains(leak), "platform view leaked {leak}: {body}");
    }
    let view: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(view["view"]["rows"].as_array().map(Vec::len), Some(2));
    assert_eq!(view["view"]["opportunities_total"], 2);
    assert_eq!(
        view["view"]["book"]["annualized_spend_usd"]["value"],
        "2000"
    );

    // Every route that returns rows is closed to a platform key, including the
    // ones that would otherwise admit its opportunities.
    let b_run = format!("/api/runs/{}", f.b_run);
    for route in LISTING_ROUTES.iter().copied().chain([
        b_run.as_str(),
        "/api/programs",
        "/api/programs/distributor",
    ]) {
        let (status, body) = get(&f.app, route, Some(SERVICE_KEY), platform).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{route}: {body}");
    }
}

#[tokio::test]
async fn only_a_platform_program_has_a_platform_view() {
    let f = fixture("platform-only").await;
    let alpha = Some(("alpha", f.a_key.as_str()));
    for route in [
        "/api/programs/alpha/platform",
        "/api/programs/distributor/platform",
    ] {
        let (status, _) = get(&f.app, route, Some(SERVICE_KEY), alpha).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "a sponsor key opens no platform view: {route}"
        );
    }
    let (status, _) = get(
        &f.app,
        "/api/programs/alpha/platform",
        Some(SERVICE_KEY),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a sponsor program has no platform view"
    );
    let (status, body) = get(
        &f.app,
        "/api/programs/distributor/platform",
        Some(SERVICE_KEY),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the operator previews it: {body}");
    for leak in SPONSOR_IDENTITY {
        assert!(
            !body.contains(leak),
            "even the operator preview is the platform's view: {leak}"
        );
    }
    let (status, _) = get(&f.app, "/api/programs/distributor/platform", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
