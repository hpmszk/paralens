//! ParaLens transaction-intelligence HTTP API.
//!
//! A thin Axum wrapper around the engine entry point
//! `analyze_transaction(...) -> TransactionAnalysis`, exposing the public
//! `TxReport` JSON projection over `POST /analyze`.
//!
//! This is the **transaction** engine only: all on-chain data (tx, trace,
//! prestate, logs) is sourced from **QuickNode** via [`ChainnodesProvider`].
//! HyperSync belongs to the separate wallet engine and is intentionally absent.
//!
//! Stateless by design — no `.paralens_data` disk cache — so it runs cleanly on
//! Railway's ephemeral filesystem. The registry snapshot is embedded at compile
//! time so the binary needs no source tree at runtime.
//!
//! Env:
//!   - `QUICKNODE_RPC_URL` (or `TRACE_RPC_URL` / `CHAINNODES_API_KEY`) — required,
//!     a trace + prestate capable archive endpoint.
//!   - `ETH_RPC_URL` — optional valuation RPC (defaults to the QuickNode URL).
//!   - `PORT` — listen port (Railway injects this; defaults to 8080).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::State,
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tower_http::cors::CorsLayer;

use paralens::analysis::{analyze_transaction, AnalyzeOptions};
use paralens::presentation::tx_report::{tx_report, TxReport};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{ChainId, ChainProvider, ChainnodesProvider};
use paralens::registry::{load_registry_from_slice, RegistryResolverImpl};

/// Registry snapshot embedded at compile time so the deployed binary needs no
/// source tree on disk (mirrors `paralens.rs::load_default_registry`).
const ETHEREUM_REGISTRY_YAML: &str = paralens::registry::EMBEDDED_ETHEREUM_V1_YAML;

#[derive(Clone)]
struct AppState {
    registry: Arc<RegistryResolverImpl>,
    quicknode_url: Arc<String>,
    valuation_rpc_url: Arc<String>,
    /// Shared secret required in the `x-api-key` header to reach `/analyze`.
    /// `None` when `API_KEY` is unset (the endpoint is then unauthenticated —
    /// only acceptable for local development).
    api_key: Option<Arc<String>>,
    /// Path to a precomputed `protocol_intel.json` (env `PROTOCOL_INTEL_PATH`).
    /// The protocol endpoints re-read it per request, so a regenerated report is
    /// served without a restart. `None` disables the endpoints with a clear 404.
    protocol_intel_path: Option<Arc<String>>,
}

#[derive(Debug, Deserialize)]
struct AnalyzeRequest {
    /// Chain name or id. Only Ethereum mainnet is supported today.
    #[serde(default = "default_chain")]
    chain: String,
    tx_hash: String,
}

fn default_chain() -> String {
    "ethereum".to_string()
}

#[derive(Debug, Serialize)]
struct ApiErrorBody {
    error: String,
}

/// Handler error that renders as `{ "error": "..." }` with a status code.
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn upstream(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: message.into(),
        }
    }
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    // Resolve the QuickNode trace endpoint once at startup; fail fast if absent.
    let quicknode_url = trace_rpc_url_from_env().ok_or_else(|| {
        anyhow::anyhow!(
            "trace RPC URL required (set QUICKNODE_RPC_URL, TRACE_RPC_URL, or CHAINNODES_API_KEY)"
        )
    })?;
    let valuation_rpc_url = std::env::var("ETH_RPC_URL").unwrap_or_else(|_| quicknode_url.clone());

    let snapshot = load_registry_from_slice(
        ETHEREUM_REGISTRY_YAML.as_bytes(),
        "embedded ethereum_v1.yaml",
    )?;
    let registry = Arc::new(RegistryResolverImpl::new(snapshot));

    // Shared secret guarding `/analyze`. The Next.js proxy (which performs the
    // per-user waitlist check) holds this key and forwards it as `x-api-key`;
    // direct public callers without it are rejected. If unset, the endpoint is
    // left open and we warn loudly — only suitable for local development.
    let api_key = std::env::var("API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .map(|k| Arc::new(k.trim().to_string()));
    if api_key.is_none() {
        eprintln!(
            "WARNING: API_KEY is unset — /analyze is UNAUTHENTICATED. Set API_KEY before exposing this server publicly."
        );
    }

    let protocol_intel_path = std::env::var("PROTOCOL_INTEL_PATH")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .map(|p| Arc::new(p.trim().to_string()));

    let state = AppState {
        registry,
        quicknode_url: Arc::new(quicknode_url),
        valuation_rpc_url: Arc::new(valuation_rpc_url),
        api_key,
        protocol_intel_path,
    };

    // `/health` stays open for load-balancer probes; `/analyze` is gated by the
    // `x-api-key` middleware below.
    let app = Router::new()
        .route("/health", get(health))
        .route(
            "/analyze",
            post(analyze).route_layer(middleware::from_fn_with_state(
                state.clone(),
                require_api_key,
            )),
        )
        .route(
            "/protocol/morpho",
            get(protocol_full).route_layer(middleware::from_fn_with_state(
                state.clone(),
                require_api_key,
            )),
        )
        .route(
            "/protocol/morpho/:section",
            get(protocol_section).route_layer(middleware::from_fn_with_state(
                state.clone(),
                require_api_key,
            )),
        )
        .layer(CorsLayer::permissive())
        .with_state(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    eprintln!("paralens transaction API listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> &'static str {
    "ok"
}

/// Reject `/analyze` requests whose `x-api-key` header does not match the
/// configured `API_KEY`. When no key is configured the request passes through
/// (see the startup warning). Uses a constant-time comparison.
async fn require_api_key(
    State(state): State<AppState>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let Some(expected) = state.api_key.as_deref() else {
        return next.run(request).await;
    };

    let provided = request
        .headers()
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        next.run(request).await
    } else {
        ApiError {
            status: StatusCode::UNAUTHORIZED,
            message: "missing or invalid API key".to_string(),
        }
        .into_response()
    }
}

/// Length-independent constant-time byte comparison to avoid leaking the key
/// via response timing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn analyze(
    State(state): State<AppState>,
    Json(req): Json<AnalyzeRequest>,
) -> Result<Json<TxReport>, ApiError> {
    let chain_id = parse_chain(&req.chain)?;
    let tx_hash = req
        .tx_hash
        .trim()
        .parse()
        .map_err(|_| ApiError::bad_request(format!("invalid tx_hash `{}`", req.tx_hash)))?;

    // Stateless QuickNode provider (no DataStore): every request hits QuickNode.
    let provider = ChainnodesProvider::new(state.quicknode_url.as_str(), chain_id)
        .map_err(|e| ApiError::upstream(format!("provider init failed: {e}")))?;

    // Prestate balance diff is best-effort, mirroring the CLI: a missing diff
    // degrades native-balance economics but does not fail the request.
    let balance_diff = provider.fetch_prestate_diff(tx_hash).await.unwrap_or(None);

    let analysis = analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id,
            registry: &state.registry,
            classifier_version: 1,
            price_rpc_url: Some(state.valuation_rpc_url.as_str()),
            balance_diff,
            on_stage: None,
        },
    )
    .await
    .map_err(|e| ApiError::upstream(format!("analysis failed: {e:#}")))?;

    let report = tx_report(&analysis, chain_id.as_u64(), &state.registry);
    Ok(Json(report))
}

/// Parse the request `chain` field. Only Ethereum mainnet is supported today;
/// anything else is a client error rather than a silent default.
fn parse_chain(value: &str) -> Result<ChainId, ApiError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "ethereum" | "mainnet" | "eth" | "1" => Ok(ChainId::Ethereum),
        other => Err(ApiError::bad_request(format!(
            "unsupported chain `{other}` (only `ethereum` is supported)"
        ))),
    }
}

/// Load the precomputed protocol report from disk (fresh on every request).
fn load_protocol_intel(state: &AppState) -> Result<serde_json::Value, ApiError> {
    let path = state.protocol_intel_path.as_deref().ok_or(ApiError {
        status: StatusCode::NOT_FOUND,
        message: "protocol intelligence not configured (set PROTOCOL_INTEL_PATH)".to_string(),
    })?;
    let bytes = std::fs::read(path).map_err(|e| ApiError {
        status: StatusCode::NOT_FOUND,
        message: format!("protocol_intel.json unavailable at {path}: {e}"),
    })?;
    serde_json::from_slice(&bytes)
        .map_err(|e| ApiError::upstream(format!("protocol_intel.json is not valid JSON: {e}")))
}

/// `GET /protocol/morpho` — the full `ProtocolIntelReport` v2.
async fn protocol_full(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    load_protocol_intel(&state).map(Json)
}

/// `GET /protocol/morpho/{section}` — one report section
/// (`markets` | `vaults` | `liquidations` | `risk` | `users` | `usage` | `data_quality`).
async fn protocol_section(
    State(state): State<AppState>,
    axum::extract::Path(section): axum::extract::Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    const SECTIONS: [&str; 7] =
        ["markets", "vaults", "liquidations", "risk", "users", "usage", "data_quality"];
    if !SECTIONS.contains(&section.as_str()) {
        return Err(ApiError::bad_request(format!(
            "unknown section `{section}` (one of {SECTIONS:?})"
        )));
    }
    let full = load_protocol_intel(&state)?;
    full.get(&section).cloned().map(Json).ok_or_else(|| ApiError {
        status: StatusCode::NOT_FOUND,
        message: format!("section `{section}` missing from the report"),
    })
}
