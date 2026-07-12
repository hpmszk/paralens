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
//! No `.paralens_data` disk cache — it runs cleanly on Railway's ephemeral
//! filesystem. The registry snapshot is embedded at compile time so the binary
//! needs no source tree at runtime. Request-time work is minimized instead by
//! serving precomputed artifacts: the protocol report is held in RAM (reloaded
//! only when the file's mtime changes) and `/analyze` responses are served from
//! `TX_REPORT_CACHE_DIR` when present (write-through on miss).
//!
//! Env:
//!   - `QUICKNODE_RPC_URL` (or `TRACE_RPC_URL` / `CHAINNODES_API_KEY`) — required,
//!     a trace + prestate capable archive endpoint.
//!   - `ETH_RPC_URL` — optional valuation RPC (defaults to the QuickNode URL).
//!   - `PORT` — listen port (Railway injects this; defaults to 8080).
//!   - `PROTOCOL_INTEL_PATH` — optional precomputed `protocol_intel.json`.
//!   - `TX_REPORT_CACHE_DIR` — optional directory of precomputed `TxReport`
//!     JSONs (`{dir}/{chain_id}/{tx_hash}.json`); cache hits skip all RPC.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{header, Request, StatusCode},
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

/// Multi-chain registry snapshot embedded at compile time so the deployed
/// binary needs no source tree on disk (mirrors `paralens.rs`).
const EMBEDDED_REGISTRY_YAML: &str = paralens::registry::EMBEDDED_REGISTRY_YAML;

#[derive(Clone)]
struct AppState {
    registry: Arc<RegistryResolverImpl>,
    /// The chain this process is configured to serve (env `PARALENS_CHAIN`,
    /// default Ethereum). The provider below is bound to it, so `/analyze`
    /// requests must target the same chain.
    chain_id: ChainId,
    /// One provider for the process. Its internal trace cache and HTTP
    /// connection pool are shared across requests, so repeat analyses of the
    /// same tx skip the expensive `debug_traceTransaction` round-trip. Bound to
    /// `chain_id` at startup.
    provider: Arc<ChainnodesProvider>,
    valuation_rpc_url: Arc<String>,
    /// Shared secret required in the `x-api-key` header to reach `/analyze`.
    /// `None` when `API_KEY` is unset (the endpoint is then unauthenticated —
    /// only acceptable for local development).
    api_key: Option<Arc<String>>,
    /// Path to a precomputed `protocol_intel.json` (env `PROTOCOL_INTEL_PATH`).
    /// Held in RAM via `intel_cache` and reloaded when the file changes, so a
    /// regenerated report is served without a restart. `None` disables the
    /// endpoints with a clear 404.
    protocol_intel_path: Option<Arc<String>>,
    /// Parsed + pre-serialized protocol report, keyed by the file's
    /// (mtime, len) so a republished file is picked up on the next request.
    intel_cache: Arc<tokio::sync::RwLock<Option<Arc<IntelCache>>>>,
    /// Directory of precomputed `TxReport` JSONs (env `TX_REPORT_CACHE_DIR`).
    /// `/analyze` serves from here when possible and writes back on miss.
    tx_report_cache_dir: Option<Arc<String>>,
    /// Directory of per-wallet behavioral profiles (`<address>.json`, written
    /// by `morpho --profiles`; env `PROTOCOL_WALLET_PROFILES_DIR`). Profiles
    /// are small and read per request — the file mtime IS the cache key.
    wallet_profiles_dir: Option<Arc<String>>,
}

/// Sections a `ProtocolIntelReport` can be sliced into over the API.
const SECTIONS: [&str; 7] = [
    "markets",
    "vaults",
    "liquidations",
    "risk",
    "users",
    "usage",
    "data_quality",
];

/// In-RAM copy of `protocol_intel.json`: the raw file bytes for the full
/// endpoint plus each section pre-serialized, so steady-state requests do no
/// disk I/O, no parsing, and no serialization.
struct IntelCache {
    mtime: SystemTime,
    len: u64,
    full: Bytes,
    sections: HashMap<&'static str, Bytes>,
}

#[derive(Debug, Deserialize)]
struct AnalyzeRequest {
    /// Chain name or id. Optional; defaults to the chain this server is
    /// configured for (`PARALENS_CHAIN`). When present, it must match it.
    #[serde(default)]
    chain: Option<String>,
    tx_hash: String,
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

    let snapshot =
        load_registry_from_slice(EMBEDDED_REGISTRY_YAML.as_bytes(), "embedded registry yaml")?;
    let registry = Arc::new(RegistryResolverImpl::new(snapshot));

    // Chain this server serves; the provider below binds to it. Defaults to
    // Ethereum so existing deployments are unchanged.
    let chain_id = std::env::var("PARALENS_CHAIN")
        .ok()
        .and_then(|value| ChainId::parse(&value))
        .unwrap_or(ChainId::Ethereum);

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

    let tx_report_cache_dir = std::env::var("TX_REPORT_CACHE_DIR")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .map(|p| Arc::new(p.trim().to_string()));

    let wallet_profiles_dir = std::env::var("PROTOCOL_WALLET_PROFILES_DIR")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .map(|p| Arc::new(p.trim().to_string()));

    let provider = Arc::new(ChainnodesProvider::new(&quicknode_url, chain_id)?);

    let state = AppState {
        registry,
        chain_id,
        provider,
        valuation_rpc_url: Arc::new(valuation_rpc_url),
        api_key,
        protocol_intel_path,
        intel_cache: Arc::new(tokio::sync::RwLock::new(None)),
        tx_report_cache_dir,
        wallet_profiles_dir,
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
        .route(
            "/protocol/morpho/wallet/:address",
            get(protocol_wallet).route_layer(middleware::from_fn_with_state(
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
    eprintln!(
        "paralens transaction API listening on http://{addr} (chain: {})",
        chain_id.slug()
    );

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
) -> Result<Response, ApiError> {
    let chain_id = match &req.chain {
        Some(value) => parse_chain(value, state.chain_id)?,
        None => state.chain_id,
    };
    let tx_hash = req
        .tx_hash
        .trim()
        .parse()
        .map_err(|_| ApiError::bad_request(format!("invalid tx_hash `{}`", req.tx_hash)))?;

    // Precomputed fast path: serve the report minted by an earlier request or
    // by the batch pipeline's warm step. Any read error falls through to live.
    let cache_path = tx_report_cache_path(&state, chain_id, tx_hash);
    if let Some(path) = &cache_path {
        if let Ok(bytes) = tokio::fs::read(path).await {
            return Ok(json_bytes_response(Bytes::from(bytes)));
        }
    }

    // Prestate balance diff is best-effort, mirroring the CLI: a missing diff
    // degrades native-balance economics but does not fail the request.
    let provider = state.provider.as_ref();
    let balance_diff = provider.fetch_prestate_diff(tx_hash).await.unwrap_or(None);

    let analysis = analyze_transaction(
        provider,
        tx_hash,
        AnalyzeOptions {
            chain_id,
            registry: &state.registry,
            classifier_version: 1,
            price_rpc_url: Some(state.valuation_rpc_url.as_str()),
            price_snapshot: None,            balance_diff,
            on_stage: None,
        },
    )
    .await
    .map_err(|e| ApiError::upstream(format!("analysis failed: {e:#}")))?;

    let report: TxReport = tx_report(&analysis, chain_id.as_u64(), &state.registry);
    let body = serde_json::to_vec(&report)
        .map_err(|e| ApiError::upstream(format!("report serialization failed: {e}")))?;

    // Write-through: a failed cache write must not fail the request.
    if let Some(path) = &cache_path {
        if let Err(e) = write_atomic(path, &body) {
            eprintln!("warn: tx report cache write failed at {}: {e}", path.display());
        }
    }

    Ok(json_bytes_response(Bytes::from(body)))
}

/// `{TX_REPORT_CACHE_DIR}/{chain_id}/{tx_hash}.json`, when caching is enabled.
fn tx_report_cache_path(
    state: &AppState,
    chain_id: ChainId,
    tx_hash: alloy_primitives::B256,
) -> Option<PathBuf> {
    let dir = state.tx_report_cache_dir.as_deref()?;
    Some(
        Path::new(dir)
            .join(chain_id.as_u64().to_string())
            .join(format!("{tx_hash}.json")),
    )
}

/// Write `bytes` to `path` via tmp + rename so concurrent readers never see a
/// torn file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// A JSON response built from already-serialized bytes (no re-serialization).
fn json_bytes_response(bytes: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], bytes).into_response()
}

/// Parse the request `chain` field and validate it against the chain this
/// server is bound to. The process serves exactly one chain (its provider is
/// bound at startup), so a request for a different chain is a client error
/// rather than a silent default.
fn parse_chain(value: &str, server_chain: ChainId) -> Result<ChainId, ApiError> {
    let requested = ChainId::parse(value).ok_or_else(|| {
        ApiError::bad_request(format!("unsupported chain `{value}`"))
    })?;
    if requested != server_chain {
        return Err(ApiError::bad_request(format!(
            "this server is configured for `{}`; requested `{}`",
            server_chain.slug(),
            requested.slug()
        )));
    }
    Ok(requested)
}

/// Serve the precomputed protocol report from RAM, reloading from disk only
/// when the file's (mtime, len) changes — a republished report (atomic
/// tmp + rename) is picked up on the next request with no restart.
async fn load_protocol_intel(state: &AppState) -> Result<Arc<IntelCache>, ApiError> {
    let path = state.protocol_intel_path.as_deref().ok_or(ApiError {
        status: StatusCode::NOT_FOUND,
        message: "protocol intelligence not configured (set PROTOCOL_INTEL_PATH)".to_string(),
    })?;
    let meta = std::fs::metadata(path).map_err(|e| ApiError {
        status: StatusCode::NOT_FOUND,
        message: format!("protocol_intel.json unavailable at {path}: {e}"),
    })?;
    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let len = meta.len();

    {
        let guard = state.intel_cache.read().await;
        if let Some(cached) = guard.as_ref() {
            if cached.mtime == mtime && cached.len == len {
                return Ok(Arc::clone(cached));
            }
        }
    }

    let bytes = std::fs::read(path).map_err(|e| ApiError {
        status: StatusCode::NOT_FOUND,
        message: format!("protocol_intel.json unavailable at {path}: {e}"),
    })?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| ApiError::upstream(format!("protocol_intel.json is not valid JSON: {e}")))?;
    let mut sections = HashMap::new();
    for name in SECTIONS {
        if let Some(section) = value.get(name) {
            let body = serde_json::to_vec(section).map_err(|e| {
                ApiError::upstream(format!("section `{name}` serialization failed: {e}"))
            })?;
            sections.insert(name, Bytes::from(body));
        }
    }
    let cache = Arc::new(IntelCache {
        mtime,
        len,
        full: Bytes::from(bytes),
        sections,
    });
    *state.intel_cache.write().await = Some(Arc::clone(&cache));
    Ok(cache)
}

/// `GET /protocol/morpho` — the full `ProtocolIntelReport` v2.
async fn protocol_full(State(state): State<AppState>) -> Result<Response, ApiError> {
    let cache = load_protocol_intel(&state).await?;
    Ok(json_bytes_response(cache.full.clone()))
}

/// `GET /protocol/morpho/wallet/{address}` — one wallet's behavioral profile
/// (written by `morpho --profiles`). Profiles are a few KB and refreshed by
/// the aggregation cron, so they are read per request — no cache layer.
async fn protocol_wallet(
    State(state): State<AppState>,
    axum::extract::Path(address): axum::extract::Path<String>,
) -> Result<Response, ApiError> {
    let dir = state.wallet_profiles_dir.as_deref().ok_or(ApiError {
        status: StatusCode::NOT_FOUND,
        message: "wallet profiles not configured (set PROTOCOL_WALLET_PROFILES_DIR)".to_string(),
    })?;
    let address = address.trim().to_ascii_lowercase();
    // Strict address shape — this string becomes a file path component.
    if address.len() != 42
        || !address.starts_with("0x")
        || !address[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(ApiError::bad_request(
            "invalid address (want 0x + 40 hex chars)",
        ));
    }
    let path = std::path::Path::new(dir).join(format!("{address}.json"));
    let bytes = std::fs::read(&path).map_err(|_| ApiError {
        status: StatusCode::NOT_FOUND,
        message: format!("no profile for {address} — only leaderboard wallets carry profiles"),
    })?;
    Ok(json_bytes_response(Bytes::from(bytes)))
}

/// `GET /protocol/morpho/{section}` — one report section
/// (`markets` | `vaults` | `liquidations` | `risk` | `users` | `usage` | `data_quality`).
async fn protocol_section(
    State(state): State<AppState>,
    axum::extract::Path(section): axum::extract::Path<String>,
) -> Result<Response, ApiError> {
    if !SECTIONS.contains(&section.as_str()) {
        return Err(ApiError::bad_request(format!(
            "unknown section `{section}` (one of {SECTIONS:?})"
        )));
    }
    let cache = load_protocol_intel(&state).await?;
    cache
        .sections
        .get(section.as_str())
        .map(|bytes| json_bytes_response(bytes.clone()))
        .ok_or_else(|| ApiError {
            status: StatusCode::NOT_FOUND,
            message: format!("section `{section}` missing from the report"),
        })
}
