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
//! ## Access
//!
//! Every read resolves to a [`Scope`] first, in one extractor, and every
//! handler filters through it — so which runs a caller may see is decided in
//! exactly one place, not re-derived per route.
//!
//!   - `Authorization: Bearer $INCENTIVES_API_KEY` is required on `/api/*`
//!     whenever that variable is set. Only the web server holds it; the
//!     browser never calls this API.
//!   - `x-program: <slug>` + `x-share-key: <key>` narrows the scope to that
//!     program's opportunities. A wrong key and an unknown slug are the same
//!     404, so a link's existence is not an oracle.
//!   - Neither header: the operator's scope, every run.
//!
//! Env:
//!   - `PARALENS_DATA_DIR`        run store root (default `.paralens_data`)
//!   - `PARALENS_STORAGE_BACKEND` local | s3 | r2 | supabase
//!   - `DATABASE_URL`             optional Postgres run store; falls back to files
//!   - `INCENTIVES_API_KEY`       service bearer required on `/api/*` (unset: open, dev only)
//!   - `PORT` / `INCENTIVES_API_PORT` listen port (default 8090)
//!   - `INCENTIVES_API_CORS`      comma-separated allowed origins (default: any)

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    async_trait,
    extract::{FromRequestParts, Path, Query, State},
    http::{header, request::Parts, HeaderValue, Method, StatusCode},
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
use paralens_incentives::economics::platform::{platform_view, PlatformView};
use paralens_incentives::economics::rollup::{
    benchmark, program_rollup, select_readings, Benchmark, ProgramRollup,
};
use paralens_incentives::program::{Audience, Program, ProgramInfo, Scope};
use paralens_incentives::report::artifact::{CampaignReport, RunSummary};
use paralens_incentives::run::cohort::CohortReport;
use paralens_incentives::seal::Sealed;
use paralens_incentives::store::{
    file::FileRunStore, pg::PgRunStore, CohortStore, ProgramStore, RunStore, StoredCohort,
    VerifyStore,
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
pub struct AppState {
    store: Arc<dyn RunStore>,
    /// Same object as `store`; both backends implement every store trait, and
    /// holding each handle avoids a downcast at every route.
    cohorts: Arc<dyn CohortStore>,
    programs: Arc<dyn ProgramStore>,
    verifies: Arc<dyn VerifyStore>,
    listing: Arc<RwLock<CachedListing>>,
    /// blake3 of `INCENTIVES_API_KEY`, compared in constant time. `None` leaves
    /// `/api/*` open, which is for local development only.
    service_key: Option<blake3::Hash>,
}

impl AppState {
    /// A state over one backend that implements every store trait.
    pub fn new<S>(store: Arc<S>, service_key: Option<&str>) -> Self
    where
        S: RunStore + CohortStore + ProgramStore + VerifyStore + 'static,
    {
        Self {
            store: store.clone(),
            cohorts: store.clone(),
            verifies: store.clone(),
            programs: store,
            listing: Arc::new(RwLock::new(None)),
            service_key: service_key
                .filter(|key| !key.is_empty())
                .map(|key| blake3::hash(key.as_bytes())),
        }
    }

    /// The listing as `scope` may see it, newest first.
    async fn visible(&self, scope: &Scope) -> Result<Arc<Vec<RunSummary>>, ApiError> {
        let all = self.summaries().await?;
        Ok(match scope {
            Scope::All => all,
            Scope::Program(_) => Arc::new(
                all.iter()
                    .filter(|run| scope.admits(run))
                    .cloned()
                    .collect(),
            ),
        })
    }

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

    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "missing or invalid service key".into(),
        }
    }
}

// ---------------------------------------------------------------- access

const PROGRAM_HEADER: &str = "x-program";
const SHARE_KEY_HEADER: &str = "x-share-key";

/// The [`Scope`] a request resolved to. Taking this as an argument is how a
/// handler declares it reads runs; there is no other way to reach them.
struct RequestScope(Scope);

#[async_trait]
impl FromRequestParts<AppState> for RequestScope {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let scope = resolve_scope(parts, state).await?;
        // A platform key reads its own view and nothing else. Every other
        // route returns sponsor-identifying rows, so to them a platform key is
        // the same 404 as a wrong key.
        if scope
            .program()
            .is_some_and(|program| program.audience == Audience::Platform)
        {
            return Err(ApiError::not_found("not found"));
        }
        Ok(Self(scope))
    }
}

/// The scope a platform view may be read under: the operator, or a program
/// whose audience is the platform. Decided beside [`RequestScope`] so the two
/// cannot drift: both resolve through [`resolve_scope`].
struct PlatformScope(Scope);

#[async_trait]
impl FromRequestParts<AppState> for PlatformScope {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let scope = resolve_scope(parts, state).await?;
        if scope
            .program()
            .is_some_and(|program| program.audience != Audience::Platform)
        {
            return Err(ApiError::not_found("not found"));
        }
        Ok(Self(scope))
    }
}

/// Check the service bearer, then resolve an optional program + share key.
async fn resolve_scope(parts: &Parts, state: &AppState) -> Result<Scope, ApiError> {
    if let Some(expected) = &state.service_key {
        let presented = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(|key| blake3::hash(key.trim().as_bytes()));
        // `blake3::Hash` equality is constant-time.
        if presented.as_ref() != Some(expected) {
            return Err(ApiError::unauthorized());
        }
    }

    let header_text = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let Some(slug) = header_text(PROGRAM_HEADER) else {
        return Ok(Scope::All);
    };
    // Same answer for an unknown program, a missing key and a wrong key.
    let hidden = || ApiError::not_found("not found");
    let key = header_text(SHARE_KEY_HEADER).ok_or_else(hidden)?;
    let program = state
        .programs
        .load_program(slug)
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?
        .ok_or_else(hidden)?;
    if !program.accepts(key) {
        return Err(hidden());
    }
    Ok(Scope::Program(program))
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

/// A program as its sponsor reads it.
///
/// Everything here is a projection of stored runs, computed on read: the
/// rollup sums the program's latest closed window per opportunity, and the
/// benchmark places it among every other opportunity in the store.
#[derive(Serialize)]
struct ProgramView {
    program: ProgramInfo,
    rollup: ProgramRollup,
    /// The runs the rollup read: each opportunity's latest final window.
    readings: Vec<RunSummary>,
    /// Opportunities whose windows are all still open, as their latest run.
    open: Vec<RunSummary>,
    /// The field. Other programs are anonymized for a sponsor's scope.
    benchmark: Benchmark,
    /// Per reading's campaign id, the cohort run the report may cite for
    /// retention: the newest final one that measured anything. Absent for a
    /// campaign with no citable run.
    retention: BTreeMap<String, paralens_incentives::run::cohort::RetentionSummary>,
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
    RequestScope(scope): RequestScope,
    Query(filter): Query<RunFilter>,
) -> Result<Json<Vec<RunSummary>>, ApiError> {
    let all = state.visible(&scope).await?;
    Ok(Json(
        all.iter()
            .filter(|run| filter.matches(run))
            .cloned()
            .collect(),
    ))
}

async fn get_run(
    State(state): State<AppState>,
    RequestScope(scope): RequestScope,
    Path(run_id): Path<String>,
) -> Result<Json<RunDetail>, ApiError> {
    let run_id = normalize_run_id(&run_id);
    let report = state
        .store
        .load_run(&run_id)
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?
        .filter(|report| scope.admits_opportunity(&report.campaign.opportunity_id))
        .ok_or_else(|| ApiError::not_found(format!("no run {run_id}")))?;

    let matches = report.verify_hash().unwrap_or(false);
    let integrity = Integrity {
        hash_matches: matches,
        recomputed_hash: matches.then(|| report.output_hash.clone()),
        trusts_merkl: report.trusts_merkl(),
    };
    let thin = rust_decimal::Decimal::from_str_exact(THIN_HEALTH_FACTOR)
        .unwrap_or(rust_decimal::Decimal::ONE);
    let composition = capital_composition(
        &report.recipients,
        &report.coverage,
        thin,
        report
            .metrics
            .get(paralens_incentives::economics::rollup::SPEND),
    );

    Ok(Json(RunDetail {
        report,
        integrity,
        composition,
    }))
}

async fn list_campaigns(
    State(state): State<AppState>,
    RequestScope(scope): RequestScope,
) -> Result<Json<Vec<CampaignGroup>>, ApiError> {
    let all = state.visible(&scope).await?;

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
    RequestScope(scope): RequestScope,
    Path(campaign_id): Path<String>,
) -> Result<Json<CohortResponse>, ApiError> {
    if !scope.admits_campaign(&campaign_id, &state.summaries().await?) {
        return Err(ApiError::not_found(format!("no campaign {campaign_id}")));
    }
    let stored = state
        .cohorts
        .cohorts_for_campaign(&campaign_id)
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?;
    Ok(Json(cohort_response(campaign_id, stored)))
}

async fn all_cohorts(
    State(state): State<AppState>,
    RequestScope(scope): RequestScope,
) -> Result<Json<BTreeMap<String, CohortResponse>>, ApiError> {
    let stored = state
        .cohorts
        .list_cohorts()
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?;
    let listing = state.summaries().await?;

    let mut grouped: BTreeMap<String, Vec<StoredCohort>> = BTreeMap::new();
    for entry in stored
        .into_iter()
        .filter(|entry| scope.admits_campaign(&entry.report.campaign_id, &listing))
    {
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

async fn overview(
    State(state): State<AppState>,
    RequestScope(scope): RequestScope,
) -> Result<Json<Overview>, ApiError> {
    let all = state.visible(&scope).await?;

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
        annualized_spend_usd: (spend_campaigns > 0).then(|| spend_total.normalize().to_string()),
        annualized_spend_campaigns: spend_campaigns,
        refusal_reasons,
    }))
}

/// Every program, for the operator. A sponsor's scope sees none of them —
/// not even its own through this route, which exists to enumerate.
async fn list_programs(
    State(state): State<AppState>,
    RequestScope(scope): RequestScope,
) -> Result<Json<Vec<ProgramInfo>>, ApiError> {
    if scope != Scope::All {
        return Err(ApiError::not_found("not found"));
    }
    let programs = state
        .programs
        .list_programs()
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?;
    Ok(Json(programs.iter().map(Program::info).collect()))
}

async fn get_program(
    State(state): State<AppState>,
    RequestScope(scope): RequestScope,
    Path(slug): Path<String>,
) -> Result<Json<ProgramView>, ApiError> {
    let program = match &scope {
        Scope::Program(program) if program.slug == slug => program.clone(),
        Scope::Program(_) => return Err(ApiError::not_found("not found")),
        // The operator previews any program exactly as its sponsor sees it.
        Scope::All => state
            .programs
            .load_program(&slug)
            .await
            .map_err(|error| ApiError::backend(error.to_string()))?
            .ok_or_else(|| ApiError::not_found("not found"))?,
    };

    let listing = state.summaries().await?;
    let member = |run: &RunSummary| program.includes(&run.campaign.opportunity_id);
    let selection = select_readings(&listing, member);
    let rollup = program_rollup(&selection);
    let field = benchmark(
        &listing,
        member,
        matches!(scope, Scope::Program(_)),
        rollup.effective_cost_of_capital.as_ref(),
    );

    let mut retention = BTreeMap::new();
    for reading in &selection.readings {
        let campaign_id = &reading.campaign.campaign_id;
        let stored = state
            .cohorts
            .cohorts_for_campaign(campaign_id)
            .await
            .map_err(|error| ApiError::backend(error.to_string()))?;
        if let Some(report) = paralens_incentives::run::cohort::citable_cohort(&stored) {
            retention.insert(campaign_id.clone(), report.retention_summary());
        }
    }

    Ok(Json(ProgramView {
        program: program.info(),
        retention,
        readings: selection.readings.into_iter().cloned().collect(),
        open: selection.open.into_iter().cloned().collect(),
        rollup,
        benchmark: field,
    }))
}

/// A platform program's view: its identity and the projection across its
/// opportunities. The program's own opportunity ids are omitted — they are the
/// one field of [`ProgramInfo`] that would identify a sponsor.
#[derive(Serialize)]
struct PlatformResponse {
    slug: String,
    name: String,
    view: PlatformView,
}

async fn get_platform(
    State(state): State<AppState>,
    PlatformScope(scope): PlatformScope,
    Path(slug): Path<String>,
) -> Result<Json<PlatformResponse>, ApiError> {
    let program = match &scope {
        Scope::Program(program) if program.slug == slug => program.clone(),
        Scope::Program(_) => return Err(ApiError::not_found("not found")),
        // The operator previews exactly what the platform's key opens.
        Scope::All => state
            .programs
            .load_program(&slug)
            .await
            .map_err(|error| ApiError::backend(error.to_string()))?
            .filter(|program| program.audience == Audience::Platform)
            .ok_or_else(|| ApiError::not_found("not found"))?,
    };
    let reader = Scope::Program(program.clone());

    let all = state.summaries().await?;
    let listing: Vec<RunSummary> = all
        .iter()
        .filter(|run| reader.admits(run))
        .cloned()
        .collect();
    let selection = select_readings(&listing, |_| true);

    let mut reports = Vec::with_capacity(selection.readings.len());
    for reading in &selection.readings {
        if let Some(report) = state
            .store
            .load_run(&reading.run_id)
            .await
            .map_err(|error| ApiError::backend(error.to_string()))?
        {
            reports.push(report);
        }
    }

    let cohorts: Vec<_> = state
        .cohorts
        .list_cohorts()
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?
        .into_iter()
        .filter(|stored| reader.admits_campaign(&stored.report.campaign_id, &listing))
        .collect();
    let verifies: Vec<_> = state
        .verifies
        .list_verifies()
        .await
        .map_err(|error| ApiError::backend(error.to_string()))?
        .into_iter()
        .filter(|stored| reader.admits_campaign(&stored.report.campaign_id, &listing))
        .collect();

    let view = platform_view(&listing, &selection, &reports, &cohorts, &verifies);
    Ok(Json(PlatformResponse {
        slug: program.slug,
        name: program.name,
        view,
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

/// Open the configured backend: Postgres when `DATABASE_URL` is set, files
/// otherwise.
pub async fn open_state() -> anyhow::Result<AppState> {
    let service_key = std::env::var("INCENTIVES_API_KEY").ok();
    if service_key.as_deref().is_none_or(str::is_empty) {
        tracing::warn!("INCENTIVES_API_KEY is unset: /api/* is open to any caller (dev only)");
    }
    if let Some(pg) = PgRunStore::from_env().await? {
        tracing::info!("run store: postgres");
        return Ok(AppState::new(Arc::new(pg), service_key.as_deref()));
    }
    let root = paralens::datastore::data_dir_from_env();
    tracing::info!(root = %root.display(), "run store: files");
    Ok(AppState::new(
        Arc::new(FileRunStore::open(root)?),
        service_key.as_deref(),
    ))
}

/// Every route, over `state`.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/overview", get(overview))
        .route("/api/campaigns", get(list_campaigns))
        .route("/api/runs", get(list_runs))
        .route("/api/runs/:run_id", get(get_run))
        .route("/api/cohorts", get(all_cohorts))
        .route("/api/campaigns/:campaign_id/cohorts", get(campaign_cohorts))
        .route("/api/programs", get(list_programs))
        .route("/api/programs/:slug", get(get_program))
        .route("/api/programs/:slug/platform", get(get_platform))
        .layer(CompressionLayer::new())
        .layer(cors_layer())
        .with_state(state)
}

/// Warm the listing and serve until the process is stopped.
pub async fn serve(state: AppState) -> anyhow::Result<()> {
    // Warm the listing at boot so the first page load is not the one that pays
    // for deserializing every stored run.
    match state.summaries().await {
        Ok(runs) => tracing::info!(runs = runs.len(), "listing warmed"),
        Err(error) => tracing::warn!(error = %error.message, "listing could not be warmed"),
    }

    // Railway and most PaaS hosts assign `PORT`; the named variable is kept
    // for running beside the tx server locally.
    let port: u16 = ["PORT", "INCENTIVES_API_PORT"]
        .iter()
        .find_map(|name| std::env::var(name).ok()?.parse().ok())
        .unwrap_or(8090);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!(%addr, "incentives api listening");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router(state)).await?;
    Ok(())
}
