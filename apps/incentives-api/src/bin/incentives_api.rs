//! Read-only HTTP API over stored incentive runs.
//!
//! Every response is a projection of a sealed [`CampaignReport`] — the same
//! artifact `incentives report` wrote and `incentives replay` re-seals. Nothing
//! here computes a metric: deriving one needs Merkl and chain state, and a
//! read API that quietly re-derived would be serving numbers whose pins nobody
//! recorded.
//!
//! Two properties of the artifact are load-bearing for the UI and so are
//! surfaced rather than flattened:
//!
//!   - **Bounds.** A number arrives as `{value, bound, lineage}` and leaves the
//!     same way. The API never emits a bare float, because a caller that only
//!     received `0.386` cannot tell whether it is exact, a floor, or unbounded.
//!   - **Refusals.** A missing metric is an explicit withholding with a reason,
//!     not a null. `/api/runs` carries the reasons so a list view can say why a
//!     campaign has no cost figure without loading the whole run.
//!
//! Env:
//!   - `PARALENS_DATA_DIR`        run store root (default `.paralens_data`)
//!   - `PARALENS_STORAGE_BACKEND` local | s3 | r2 | supabase
//!   - `DATABASE_URL`             optional Postgres run store; falls back to files
//!   - `INCENTIVES_API_PORT`      listen port (default 8090)
//!   - `INCENTIVES_API_CORS`      comma-separated allowed origins (default: any)

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};

use paralens_incentives::cohort::THIN_HEALTH_FACTOR;
use paralens_incentives::economics::composition::{capital_composition, CapitalComposition};
use paralens_incentives::report::artifact::{CampaignReport, RunSummary};
use paralens_incentives::run::cohort::CohortReport;
use paralens_incentives::store::{
    file::FileRunStore, pg::PgRunStore, CohortStore, RunStore, StoredCohort,
};

/// How long a listing is reused before the store is re-read.
///
/// The CLI writes runs into the same store while this process is up, so the
/// listing cannot be loaded once at boot. It also cannot be re-read per request
/// — the file backend deserializes every run to project it. A short TTL keeps a
/// freshly written run visible within seconds without making a page load quadratic.
const LISTING_TTL: Duration = Duration::from_secs(20);

/// A listing and the moment it was read, so a reader can tell whether it is
/// still fresh without consulting the store.
type CachedListing = Option<(Instant, Arc<Vec<RunSummary>>)>;

#[derive(Clone)]
struct AppState {
    store: Arc<dyn RunStore>,
    /// Same object as `store`; both backends implement both traits, and holding
    /// the second handle avoids a downcast at every cohort route.
    cohorts: Arc<dyn CohortStore>,
    listing: Arc<RwLock<CachedListing>>,
}

impl AppState {
    /// The full listing, from cache when fresh.
    async fn summaries(&self) -> Result<Arc<Vec<RunSummary>>, ApiError> {
        if let Some((fetched_at, cached)) = self.listing.read().await.as_ref() {
            if fetched_at.elapsed() < LISTING_TTL {
                return Ok(Arc::clone(cached));
            }
        }

        let mut guard = self.listing.write().await;
        // Another task may have refreshed while this one waited for the write
        // lock; re-check rather than re-reading the store behind it.
        if let Some((fetched_at, cached)) = guard.as_ref() {
            if fetched_at.elapsed() < LISTING_TTL {
                return Ok(Arc::clone(cached));
            }
        }

        let mut runs = self
            .store
            .list_runs()
            .await
            .map_err(|error| ApiError::backend(error.to_string()))?;
        // Newest first, by when the store wrote the run.
        //
        // Write time is the only chronological signal there is: a run id is a
        // content id of the pinned inputs, and reruns of one campaign over the
        // same window share their window, versions and sampled blocks
        // identically. Ordering on any of those picks an arbitrary run and
        // calls it the latest — which in this dataset surfaced a superseded
        // Euler run, still carrying the pre-deduplication concentration and a
        // cost figure the engine has since learned to refuse.
        //
        // `stored_at` falls back to window end so a backend that cannot report
        // a write time still yields a stable, documented order rather than the
        // store's own.
        runs.sort_by(|left, right| {
            right
                .stored_at
                .cmp(&left.stored_at)
                .then_with(|| right.window.end.cmp(&left.window.end))
                .then_with(|| left.campaign.name.cmp(&right.campaign.name))
                .then_with(|| left.run_id.cmp(&right.run_id))
        });
        let runs = Arc::new(runs);
        *guard = Some((Instant::now(), Arc::clone(&runs)));
        Ok(runs)
    }
}

// ---------------------------------------------------------------- errors

struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
        }
    }

    fn backend(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
        }
    }
}

#[derive(Serialize)]
struct ApiErrorBody {
    error: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ApiErrorBody {
                error: self.message,
            }),
        )
            .into_response()
    }
}

// ---------------------------------------------------------------- payloads

/// A run with its integrity check already performed.
///
/// The hash is recomputed server-side on every read rather than trusted from
/// the stored field: a run whose bytes were edited in the store would otherwise
/// render exactly like an intact one.
#[derive(Serialize)]
struct RunDetail {
    #[serde(flatten)]
    report: CampaignReport,
    integrity: Integrity,
    /// What kind of capital the rewards sat on: equity versus the portion
    /// financed by debt, and the multiple between them.
    ///
    /// Computed on read rather than stored, because it is a pure function of
    /// the run's own recipient rows — it pins no new input, and deriving it
    /// here means every run ever sealed can show it.
    #[serde(skip_serializing_if = "Option::is_none")]
    composition: Option<CapitalComposition>,
}

#[derive(Serialize)]
struct Integrity {
    /// Whether the recomputed hash matches the sealed one.
    hash_matches: bool,
    /// The hash as recomputed now. Equal to `output_hash` when intact.
    recomputed_hash: Option<String>,
    /// Whether any reported metric was computed by trusting Merkl (invariant I8:
    /// such a run describes what Merkl published and never verifies it).
    trusts_merkl: bool,
}

/// One campaign, with its run history collapsed to the latest.
#[derive(Serialize)]
struct CampaignGroup {
    campaign_id: String,
    name: String,
    kind: String,
    compute_chain_id: u64,
    run_count: usize,
    /// The most recent run, in full summary form.
    latest: RunSummary,
    /// Every run id for this campaign, newest first, for the history view.
    run_ids: Vec<String>,
}

/// Cross-campaign rollup for the landing view.
///
/// Counts are deliberately split by what was *measured* versus what was
/// *refused*: "3 of 11 campaigns report a cost" is the headline fact about this
/// dataset, and a summary that averaged over the measured three and called it a
/// portfolio figure would be exactly the error the crate refuses to make.
#[derive(Serialize)]
struct Overview {
    runs: usize,
    campaigns: usize,
    chains: Vec<u64>,
    kinds: Vec<String>,
    /// Campaigns whose latest run publishes `effective_cost_of_capital`.
    campaigns_with_cost: usize,
    /// Campaigns whose latest run publishes a concentration figure.
    campaigns_with_concentration: usize,
    /// Campaigns whose latest run publishes a risk figure.
    campaigns_with_risk: usize,
    /// Total annualized spend across latest runs that report it, as a decimal
    /// string. Summed only over campaigns that published the metric.
    annualized_spend_usd: Option<String>,
    /// How many campaigns contributed to `annualized_spend_usd`.
    annualized_spend_campaigns: usize,
    /// Every refusal reason seen across latest runs, with how many campaigns hit it.
    refusal_reasons: BTreeMap<String, usize>,
}

/// Cohort runs for one campaign, with why there may be none.
///
/// An empty list is the common case today and means something specific: a
/// campaign's post window only exists once the campaign has ended and the
/// retention horizon has run. Saying so here keeps the caller from reading
/// "no cohort runs" as "no retention".
#[derive(Serialize)]
struct CohortResponse {
    campaign_id: String,
    runs: Vec<CohortEntry>,
    /// Seconds after a campaign ends before retention is measured.
    retention_horizon_seconds: i64,
    /// Present when `runs` is empty or nothing is final.
    unavailable_because: Option<String>,
}

#[derive(Serialize)]
struct CohortEntry {
    #[serde(flatten)]
    report: CohortReport,
    stored_at: Option<i64>,
}

impl From<StoredCohort> for CohortEntry {
    fn from(stored: StoredCohort) -> Self {
        Self {
            report: stored.report,
            stored_at: stored.stored_at,
        }
    }
}

// ---------------------------------------------------------------- filters

#[derive(Debug, Default, Deserialize)]
struct RunFilter {
    campaign: Option<String>,
    chain: Option<u64>,
    kind: Option<String>,
}

impl RunFilter {
    fn matches(&self, run: &RunSummary) -> bool {
        self.campaign
            .as_ref()
            .is_none_or(|id| run.campaign.campaign_id.eq_ignore_ascii_case(id))
            && self.chain.is_none_or(|id| run.compute_chain_id == id)
            && self
                .kind
                .as_ref()
                .is_none_or(|kind| run.campaign.kind.eq_ignore_ascii_case(kind))
    }
}

// ---------------------------------------------------------------- handlers

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok" }))
}

async fn list_runs(
    State(state): State<AppState>,
    Query(filter): Query<RunFilter>,
) -> Result<Json<Vec<RunSummary>>, ApiError> {
    let all = state.summaries().await?;
    Ok(Json(
        all.iter()
            .filter(|run| filter.matches(run))
            .cloned()
            .collect(),
    ))
}

async fn get_run(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<RunDetail>, ApiError> {
    let run_id = normalize_run_id(&run_id);
    let report = state
        .store
        .load_run(&run_id)
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("no run {run_id}")))?;

    let matches = report.verify_hash().unwrap_or(false);
    let integrity = Integrity {
        hash_matches: matches,
        recomputed_hash: matches.then(|| report.output_hash.clone()),
        trusts_merkl: report.trusts_merkl(),
    };
    let thin = rust_decimal::Decimal::from_str_exact(THIN_HEALTH_FACTOR)
        .unwrap_or(rust_decimal::Decimal::ONE);
    let composition = capital_composition(&report.recipients, &report.coverage, thin);

    Ok(Json(RunDetail {
        report,
        integrity,
        composition,
    }))
}

async fn list_campaigns(
    State(state): State<AppState>,
) -> Result<Json<Vec<CampaignGroup>>, ApiError> {
    let all = state.summaries().await?;

    // `all` is already newest-first, so the first run seen for a campaign is
    // its latest and later ones only extend the history.
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, CampaignGroup> = BTreeMap::new();
    for run in all.iter() {
        let id = run.campaign.campaign_id.clone();
        match groups.get_mut(&id) {
            Some(group) => {
                group.run_count += 1;
                group.run_ids.push(run.run_id.clone());
            }
            None => {
                order.push(id.clone());
                groups.insert(
                    id.clone(),
                    CampaignGroup {
                        campaign_id: id,
                        name: run.campaign.name.clone(),
                        kind: run.campaign.kind.clone(),
                        compute_chain_id: run.compute_chain_id,
                        run_count: 1,
                        latest: run.clone(),
                        run_ids: vec![run.run_id.clone()],
                    },
                );
            }
        }
    }

    Ok(Json(
        order
            .into_iter()
            .filter_map(|id| groups.remove(&id))
            .collect(),
    ))
}

async fn campaign_cohorts(
    State(state): State<AppState>,
    Path(campaign_id): Path<String>,
) -> Result<Json<CohortResponse>, ApiError> {
    let stored = state
        .cohorts
        .cohorts_for_campaign(&campaign_id)
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?;
    Ok(Json(cohort_response(campaign_id, stored)))
}

async fn all_cohorts(
    State(state): State<AppState>,
) -> Result<Json<BTreeMap<String, CohortResponse>>, ApiError> {
    let stored = state
        .cohorts
        .list_cohorts()
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?;

    let mut grouped: BTreeMap<String, Vec<StoredCohort>> = BTreeMap::new();
    for entry in stored {
        grouped
            .entry(entry.report.campaign_id.clone())
            .or_default()
            .push(entry);
    }

    Ok(Json(
        grouped
            .into_iter()
            .map(|(campaign_id, runs)| {
                let response = cohort_response(campaign_id.clone(), runs);
                (campaign_id, response)
            })
            .collect(),
    ))
}

/// Shared by the single-campaign and bulk cohort routes, so both describe an
/// empty result the same way.
fn cohort_response(campaign_id: String, stored: Vec<StoredCohort>) -> CohortResponse {
    let any_final = stored.iter().any(|entry| entry.report.retention_is_final);
    let unavailable_because = if stored.is_empty() {
        Some(
            "no cohort run has been produced for this campaign. Cohort mode \
             reconstructs balances across a baseline, campaign and post window, and the \
             post window only exists once the campaign has ended and the retention \
             horizon has run."
                .to_string(),
        )
    } else if !any_final {
        Some(
            "cohort runs exist but none is final: the retention horizon has not \
             elapsed, so every retained-versus-during figure in them will still move."
                .to_string(),
        )
    } else {
        None
    };

    CohortResponse {
        campaign_id,
        runs: stored.into_iter().map(CohortEntry::from).collect(),
        retention_horizon_seconds: paralens_incentives::cohort::RETENTION_HORIZON_SECONDS,
        unavailable_because,
    }
}

async fn overview(State(state): State<AppState>) -> Result<Json<Overview>, ApiError> {
    let all = state.summaries().await?;

    let mut latest_per_campaign: BTreeMap<&str, &RunSummary> = BTreeMap::new();
    for run in all.iter() {
        // First seen wins: the listing is newest-first.
        latest_per_campaign
            .entry(run.campaign.campaign_id.as_str())
            .or_insert(run);
    }
    let latest: Vec<&RunSummary> = latest_per_campaign.values().copied().collect();

    let mut chains: Vec<u64> = latest.iter().map(|run| run.compute_chain_id).collect();
    chains.sort_unstable();
    chains.dedup();

    let mut kinds: Vec<String> = latest.iter().map(|run| run.campaign.kind.clone()).collect();
    kinds.sort();
    kinds.dedup();

    let mut refusal_reasons: BTreeMap<String, usize> = BTreeMap::new();
    for run in &latest {
        for reason in &run.refusal_reasons {
            let key = serde_json::to_value(reason)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_else(|| format!("{reason:?}"));
            *refusal_reasons.entry(key).or_default() += 1;
        }
    }

    // Sum only over campaigns that published a spend figure, and report how
    // many those were, so the total is never read as covering all of them.
    let mut spend_total = rust_decimal::Decimal::ZERO;
    let mut spend_campaigns = 0usize;
    for run in &latest {
        if let Some(value) = run
            .metrics
            .get("annualized_spend_usd")
            .and_then(|metric| metric.decimal())
        {
            spend_total += value;
            spend_campaigns += 1;
        }
    }

    Ok(Json(Overview {
        runs: all.len(),
        campaigns: latest.len(),
        chains,
        kinds,
        campaigns_with_cost: latest
            .iter()
            .filter(|run| run.metrics.contains_key("effective_cost_of_capital"))
            .count(),
        campaigns_with_concentration: latest
            .iter()
            .filter(|run| run.concentration.is_some())
            .count(),
        campaigns_with_risk: latest.iter().filter(|run| run.risk.is_some()).count(),
        annualized_spend_usd: (spend_campaigns > 0)
            .then(|| spend_total.normalize().to_string()),
        annualized_spend_campaigns: spend_campaigns,
        refusal_reasons,
    }))
}

/// Accept a run id with either the `blake3:` prefix or the filesystem-safe
/// `blake3_` spelling the file store uses in its keys, so a caller can paste
/// either form.
fn normalize_run_id(raw: &str) -> String {
    if raw.starts_with("blake3_") {
        raw.replacen("blake3_", "blake3:", 1)
    } else {
        raw.to_string()
    }
}

// ---------------------------------------------------------------- wiring

fn cors_layer() -> CorsLayer {
    let base = CorsLayer::new()
        .allow_methods([Method::GET])
        .allow_headers([header::CONTENT_TYPE]);

    match std::env::var("INCENTIVES_API_CORS")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        Some(origins) => {
            let parsed: Vec<HeaderValue> = origins
                .split(',')
                .filter_map(|origin| HeaderValue::from_str(origin.trim()).ok())
                .collect();
            base.allow_origin(AllowOrigin::list(parsed))
        }
        None => base.allow_origin(AllowOrigin::any()),
    }
}

/// One backend, surfaced as both traits it implements.
async fn open_store() -> anyhow::Result<(Arc<dyn RunStore>, Arc<dyn CohortStore>)> {
    if let Some(pg) = PgRunStore::from_env().await? {
        tracing::info!("run store: postgres");
        let shared = Arc::new(pg);
        return Ok((shared.clone(), shared));
    }
    let root = paralens::datastore::data_dir_from_env();
    tracing::info!(root = %root.display(), "run store: files");
    let shared = Arc::new(FileRunStore::open(root)?);
    Ok((shared.clone(), shared))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "incentives_api=info,tower_http=warn".into()),
        )
        .init();

    let (store, cohorts) = open_store().await?;
    let state = AppState {
        store,
        cohorts,
        listing: Arc::new(RwLock::new(None)),
    };

    // Warm the listing at boot so the first page load is not the one that pays
    // for deserializing every stored run.
    match state.summaries().await {
        Ok(runs) => tracing::info!(runs = runs.len(), "listing warmed"),
        Err(error) => tracing::warn!(error = %error.message, "listing could not be warmed"),
    }

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/overview", get(overview))
        .route("/api/campaigns", get(list_campaigns))
        .route("/api/runs", get(list_runs))
        .route("/api/runs/:run_id", get(get_run))
        .route("/api/cohorts", get(all_cohorts))
        .route("/api/campaigns/:campaign_id/cohorts", get(campaign_cohorts))
        .layer(CompressionLayer::new())
        .layer(cors_layer())
        .with_state(state);

    let port: u16 = std::env::var("INCENTIVES_API_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8090);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!(%addr, "incentives api listening");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
