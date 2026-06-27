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
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tower_http::cors::CorsLayer;

use paralens::analysis::{analyze_transaction, AnalyzeOptions};
use paralens::presentation::tx_report::{tx_report, TxReport};
use paralens::reconstruction::{ChainId, ChainProvider, ChainnodesProvider};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::registry::{load_registry_from_slice, RegistryResolverImpl};

/// Registry snapshot embedded at compile time so the deployed binary needs no
/// source tree on disk (mirrors `paralens.rs::load_default_registry`).
const ETHEREUM_REGISTRY_YAML: &str =
    include_str!("../registry/ethereum_v1.yaml");

#[derive(Clone)]
struct AppState {
    registry: Arc<RegistryResolverImpl>,
    quicknode_url: Arc<String>,
    valuation_rpc_url: Arc<String>,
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
    let valuation_rpc_url =
        std::env::var("ETH_RPC_URL").unwrap_or_else(|_| quicknode_url.clone());

    let snapshot = load_registry_from_slice(
        ETHEREUM_REGISTRY_YAML.as_bytes(),
        "embedded ethereum_v1.yaml",
    )?;
    let registry = Arc::new(RegistryResolverImpl::new(snapshot));

    let state = AppState {
        registry,
        quicknode_url: Arc::new(quicknode_url),
        valuation_rpc_url: Arc::new(valuation_rpc_url),
    };

    // TODO(auth): gate `/analyze` behind an `x-api-key` middleware reading an
    // `API_KEY` env var before exposing this publicly.
    let app = Router::new()
        .route("/health", get(health))
        .route("/analyze", post(analyze))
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
    let balance_diff = provider
        .fetch_prestate_diff(tx_hash)
        .await
        .unwrap_or(None);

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
