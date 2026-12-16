//! Delivery: REST, MCP and x402 over one read model
//! (`docs/architecture/delivery.md`).

pub mod explain;
pub mod mcp;
pub mod x402;

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alloy_primitives::Address;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use paralens_findings::Subject;
use paralens_jobs::FindingsIndex;
use paralens_telemetry::Registry;
use serde_json::json;

pub use explain::{Explanation, LiveCode, RpcLive, CHAINS};
pub use x402::{Facilitator, HttpFacilitator, X402Config};

/// Everything the server reads. Built once at startup; the index is reloaded
/// by restarting (a new job version is a deploy, by design).
pub struct AppState {
    /// Data root (`feeds/`, `findings/`).
    pub root: PathBuf,
    pub index: FindingsIndex,
    pub live: BTreeMap<u64, Arc<dyn LiveCode>>,
    /// `eval/baseline.json`, served at `/v1/eval`.
    pub eval: Option<serde_json::Value>,
    pub metrics: Registry,
    pub x402: Option<X402Config>,
    pub facilitator: Option<Arc<dyn Facilitator>>,
    pub allowed_origins: Vec<String>,
    /// Requests per minute per IP on free routes; 0 disables the limit.
    pub rate_limit_per_minute: u32,
    limiter: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

impl AppState {
    #[must_use]
    pub fn new(root: PathBuf, index: FindingsIndex, metrics: Registry) -> Self {
        Self {
            root,
            index,
            live: BTreeMap::new(),
            eval: None,
            metrics,
            x402: None,
            facilitator: None,
            allowed_origins: Vec::new(),
            rate_limit_per_minute: 60,
            limiter: Mutex::new(HashMap::new()),
        }
    }

    fn allow(&self, ip: IpAddr) -> bool {
        if self.rate_limit_per_minute == 0 {
            return true;
        }
        let mut map = self.limiter.lock().expect("limiter lock");
        let now = Instant::now();
        if map.len() > 100_000 {
            map.retain(|_, (start, _)| now.duration_since(*start).as_secs() < 60);
        }
        let entry = map.entry(ip).or_insert((now, 0));
        if now.duration_since(entry.0).as_secs() >= 60 {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= self.rate_limit_per_minute
    }
}

/// An error with a stable code, rendered as `{"error": {"code", "message"}}`.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        error(self.status, self.code, &self.message)
    }
}

/// A JSON error response.
#[must_use]
pub fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

fn api_error(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError {
        status,
        code,
        message: message.into(),
    }
}

fn check_chain(chain: u64) -> Result<(), ApiError> {
    if CHAINS.contains(&chain) {
        Ok(())
    } else {
        Err(api_error(
            StatusCode::NOT_FOUND,
            "unknown_chain",
            format!("chain {chain} is not covered (1, 8453)"),
        ))
    }
}

/// The explanation for one address (shared by REST and MCP).
///
/// # Errors
/// 404 unknown chain, 400 bad address, 502 when the live read fails and nothing is stored.
pub async fn explain_for(
    state: &AppState,
    chain: u64,
    address: &str,
) -> Result<Explanation, ApiError> {
    check_chain(chain)?;
    let address: Address = address.parse().map_err(|_| {
        api_error(
            StatusCode::BAD_REQUEST,
            "invalid_address",
            "address must be 0x followed by 40 hex digits",
        )
    })?;
    let subject = Subject {
        chain_id: chain,
        address,
    };
    let stored = state.index.get(chain, address);
    let live = state.live.get(&chain).map(AsRef::as_ref);
    if live.is_none() && stored.is_empty() {
        return Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no_source",
            "no stored findings for this address and no RPC configured for this chain",
        ));
    }
    explain::explain(subject, stored, live).await.map_err(|e| {
        tracing::warn!(chain, error = %e, "live code read failed");
        api_error(
            StatusCode::BAD_GATEWAY,
            "chain_unavailable",
            "could not read code at the finalized block",
        )
    })
}

/// A stored feed (shared by REST and MCP).
///
/// # Errors
/// 404 for an unknown chain or a day with no feed, 400 for a bad date.
pub fn feed_for(state: &AppState, chain: u64, date: &str) -> Result<paralens_feed::Feed, ApiError> {
    check_chain(chain)?;
    let day = paralens_feed::Day::parse(date)
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, "invalid_date", e.to_string()))?;
    paralens_feed::read(&state.root, chain, &day.to_string())
        .map_err(|e| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "feed_unreadable",
                e.to_string(),
            )
        })?
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                "no_feed",
                format!("no feed for chain {chain} on {day}"),
            )
        })
}

async fn contract(
    State(state): State<Arc<AppState>>,
    Path((chain, address)): Path<(u64, String)>,
) -> Result<Json<Explanation>, ApiError> {
    explain_for(&state, chain, &address).await.map(Json)
}

async fn feed(
    State(state): State<Arc<AppState>>,
    Path((chain, date)): Path<(u64, String)>,
) -> Result<Json<paralens_feed::Feed>, ApiError> {
    feed_for(&state, chain, &date).map(Json)
}

async fn eval(State(state): State<Arc<AppState>>) -> Result<Json<serde_json::Value>, ApiError> {
    state.eval.clone().map(Json).ok_or_else(|| {
        api_error(
            StatusCode::NOT_FOUND,
            "no_eval",
            "no evaluation baseline loaded",
        )
    })
}

async fn healthz() -> &'static str {
    "ok"
}

async fn metrics(State(state): State<Arc<AppState>>) -> Response {
    paralens_telemetry::response(&state.metrics)
}

async fn rate_limit(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    if let Some(ip) = ip {
        if !state.allow(ip) {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "too many requests; slow down",
            );
        }
    }
    next.run(req).await
}

async fn count(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let route = req
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map_or_else(|| "unmatched".to_string(), |p| p.as_str().to_string());
    let resp = next.run(req).await;
    state.metrics.inc(
        "paralens_http_requests_total",
        "HTTP requests by route and status",
        &[("route", &route), ("status", resp.status().as_str())],
    );
    resp
}

/// The service. Serve with `into_make_service_with_connect_info::<SocketAddr>()`
/// so the per-IP limit applies.
pub fn router(state: Arc<AppState>) -> Router {
    let paid = Router::new()
        .route("/v1/contracts/{chain}/{address}", get(contract))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            x402::require_payment,
        ));
    let free = Router::new()
        .route("/v1/feed/{chain}/{date}", get(feed))
        .route("/v1/eval", get(eval))
        .route(
            "/mcp",
            post(mcp::post)
                .get(mcp::not_allowed)
                .delete(mcp::not_allowed),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit,
        ));
    Router::new()
        .merge(paid)
        .merge(free)
        .route("/healthz", get(healthz))
        .route("/metrics", get(metrics))
        .layer(axum::middleware::from_fn_with_state(state.clone(), count))
        .with_state(state)
}

/// Bind and serve until `shutdown` resolves.
///
/// # Errors
/// Returns bind and serve errors.
pub async fn serve(
    addr: SocketAddr,
    state: Arc<AppState>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "serving");
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}

#[cfg(test)]
mod tests;
