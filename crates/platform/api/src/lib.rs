//! Delivery: REST, MCP and x402 over one read model
//! (`docs/architecture/delivery.md`).

pub mod analytics;
pub mod discovery;
pub mod explain;
pub mod mcp;
pub mod pricing;
pub mod recipients;
pub mod transactions;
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
pub use transactions::{TxAnalyzer, TxError};
pub use x402::{
    CdpKey, Facilitator, FacilitatorAuth, HttpFacilitator, PayAiKey, PaymentOption, Payments,
    X402Config,
};

/// The id of one request, echoed in `x-request-id` and in the payment ledger.
#[derive(Debug, Clone)]
pub struct RequestId(pub String);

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
    /// Replay protection and the payment ledger.
    pub payments: Payments,
    /// Transaction analysis per chain.
    pub tx: BTreeMap<u64, Arc<dyn TxAnalyzer>>,
    /// Bounds concurrent transaction analyses (each is a full trace).
    pub tx_slots: Arc<tokio::sync::Semaphore>,
    pub allowed_origins: Vec<String>,
    /// Where `paralens twins follow` writes; `None` turns `check_recipient` off.
    pub twins_dir: Option<PathBuf>,
    /// Requests per minute per IP; 0 disables the limit.
    pub rate_limit_per_minute: u32,
    /// Take the client address from `X-Forwarded-For` when the connection
    /// comes from a loopback or private address (a local reverse proxy).
    pub trust_forwarded: bool,
    limiter: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    unique: analytics::UniqueClients,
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
            payments: Payments::default(),
            tx: BTreeMap::new(),
            tx_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            allowed_origins: Vec::new(),
            twins_dir: None,
            rate_limit_per_minute: 60,
            trust_forwarded: false,
            limiter: Mutex::new(HashMap::new()),
            unique: analytics::UniqueClients::default(),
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
    let mut res = (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response();
    if matches!(
        status,
        StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
    ) {
        res.headers_mut().insert(
            axum::http::header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("30"),
        );
    }
    res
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

/// Ready when at least one chain can be read and, if payments are on, a
/// facilitator is configured.
async fn readyz(State(state): State<Arc<AppState>>) -> Response {
    let chains: Vec<u64> = state.live.keys().copied().collect();
    let tx: Vec<u64> = state.tx.keys().copied().collect();
    let payments = state.x402.is_some() && state.facilitator.is_some();
    let ready = !chains.is_empty();
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({
            "ready": ready,
            "contract_chains": chains,
            "transaction_chains": tx,
            "payments": payments,
            "tx_slots_free": state.tx_slots.available_permits(),
        })),
    )
        .into_response()
}

#[derive(serde::Deserialize)]
struct BatchRequest {
    chain_id: u64,
    addresses: Vec<String>,
}

async fn batch(
    State(state): State<Arc<AppState>>,
    body: axum::body::Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let req: BatchRequest = serde_json::from_slice(&body).map_err(|_| {
        api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "body must be {\"chain_id\": integer, \"addresses\": [address, ...]}",
        )
    })?;
    let max = pricing::EXPLAIN_CONTRACTS_BATCH.max_units as usize;
    if req.addresses.is_empty() || req.addresses.len() > max {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            format!("addresses must hold 1 to {max} entries"),
        ));
    }
    check_chain(req.chain_id)?;
    let mut results = Vec::with_capacity(req.addresses.len());
    let mut ok = 0usize;
    for address in &req.addresses {
        match explain_for(&state, req.chain_id, address).await {
            Ok(e) => {
                ok += 1;
                results.push(json!({"address": address, "ok": true, "explanation": e}));
            }
            Err(e) => results.push(json!({
                "address": address,
                "ok": false,
                "error": {"code": e.code, "message": e.message},
            })),
        }
    }
    if ok == 0 {
        // Nothing useful: fail the request so it is not charged.
        return Err(api_error(
            StatusCode::BAD_GATEWAY,
            "batch_failed",
            "no address in the batch could be explained; nothing was charged",
        ));
    }
    Ok(Json(json!({
        "chain_id": req.chain_id,
        "requested": req.addresses.len(),
        "explained": ok,
        "results": results,
    })))
}

async fn metrics(State(state): State<Arc<AppState>>) -> Response {
    paralens_telemetry::response(&state.metrics)
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// The client address: the peer, or the proxy's `X-Forwarded-For` when the
/// peer is a trusted local proxy.
fn client_ip(state: &AppState, req: &Request) -> Option<IpAddr> {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())?;
    if state.trust_forwarded && is_local(peer) {
        let forwarded = req
            .headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok());
        return forwarded.or(Some(peer));
    }
    Some(peer)
}

async fn rate_limit(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let ip = client_ip(&state, &req);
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
    let client = analytics::client_family(
        req.headers()
            .get(axum::http::header::USER_AGENT)
            .and_then(|v| v.to_str().ok()),
    );
    let ip = client_ip(&state, &req);
    let started = Instant::now();
    let resp = next.run(req).await;
    let secs = started.elapsed().as_secs_f64();
    let status = resp.status();
    let class = match status.as_u16() {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        402 => "402",
        400..=499 => "4xx",
        _ => "5xx",
    };
    let m = &state.metrics;
    m.inc(
        "paralens_http_requests_total",
        "HTTP requests by route and status",
        &[("route", &route), ("status", status.as_str())],
    );
    m.inc(
        "paralens_client_requests_total",
        "HTTP requests by client family (from the User-Agent) and status class",
        &[("client", client), ("route", &route), ("class", class)],
    );
    for le in analytics::LATENCY_BUCKETS {
        if secs <= *le {
            m.inc(
                "paralens_http_request_duration_seconds_bucket",
                "Request latency histogram buckets",
                &[("route", &route), ("le", &le.to_string())],
            );
        }
    }
    m.inc(
        "paralens_http_request_duration_seconds_bucket",
        "Request latency histogram buckets",
        &[("route", &route), ("le", "+Inf")],
    );
    m.inc_by(
        "paralens_http_request_duration_seconds_sum",
        "Total request latency",
        &[("route", &route)],
        secs,
    );
    m.inc(
        "paralens_http_request_duration_seconds_count",
        "Requests timed",
        &[("route", &route)],
    );
    if let Some(ip) = ip {
        let n = state.unique.record(ip, analytics::utc_day());
        #[allow(clippy::cast_precision_loss)]
        m.set(
            "paralens_unique_clients_today",
            "Distinct client addresses seen this UTC day (keyed hashes, never stored)",
            &[],
            n as f64,
        );
    }
    resp
}

/// Lets web pages call the API: it has no cookies or sessions to protect, and
/// payment is a signature the caller sends on purpose. `/mcp` keeps its own
/// Origin check, and `/metrics` stays closed.
async fn cors(req: Request, next: Next) -> Response {
    use axum::http::{HeaderValue, Method};
    let path = req.uri().path();
    let open = path != "/mcp" && path != "/metrics";
    let preflight = req.method() == Method::OPTIONS;
    let mut resp = if open && preflight {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };
    if open {
        let h = resp.headers_mut();
        let mut set = |k: &'static str, v: &'static str| {
            h.insert(k, HeaderValue::from_static(v));
        };
        set("access-control-allow-origin", "*");
        set(
            "access-control-expose-headers",
            "PAYMENT-REQUIRED, PAYMENT-RESPONSE, X-Request-Id",
        );
        if preflight {
            set("access-control-allow-methods", "GET, POST, OPTIONS");
            set(
                "access-control-allow-headers",
                "Content-Type, PAYMENT-SIGNATURE, Access-Control-Expose-Headers",
            );
            set("access-control-max-age", "86400");
        }
    }
    resp
}

async fn request_id(mut req: Request, next: Next) -> Response {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("req_{nanos:x}{n:04x}");
    req.extensions_mut().insert(RequestId(id.clone()));
    let mut resp = next.run(req).await;
    if let Ok(v) = axum::http::HeaderValue::from_str(&id) {
        resp.headers_mut().insert("x-request-id", v);
    }
    resp
}

async fn not_found() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "not_found",
        "no such route; GET / lists every route",
    )
}

/// The service. Serve with `into_make_service_with_connect_info::<SocketAddr>()`
/// so the per-IP limit applies.
pub fn router(state: Arc<AppState>) -> Router {
    use pricing::{ANALYZE_TRANSACTION, EXPLAIN_CONTRACT, EXPLAIN_CONTRACTS_BATCH};
    let paid = Router::new()
        .route(EXPLAIN_CONTRACT.route, get(contract))
        .route(
            ANALYZE_TRANSACTION.route,
            get(transactions::get_transaction),
        )
        .route(EXPLAIN_CONTRACTS_BATCH.route, post(batch))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            x402::require_payment,
        ));
    let free = Router::new()
        .route("/v1/feed/{chain}/{date}", get(feed))
        .route("/v1/eval", get(eval))
        .route(recipients::ROUTE, get(recipients::get))
        .route(
            "/mcp",
            post(mcp::post)
                .get(mcp::not_allowed)
                .delete(mcp::not_allowed),
        );
    Router::new()
        .merge(paid)
        .merge(free)
        .merge(discovery::routes())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit,
        ))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics))
        .fallback(not_found)
        .layer(axum::middleware::from_fn_with_state(state.clone(), count))
        .layer(axum::middleware::from_fn(cors))
        .layer(axum::middleware::from_fn(request_id))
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
