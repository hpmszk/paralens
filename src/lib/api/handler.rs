//! API routes: health, readiness, entity behavior summary.

use axum::{
    Json, Router,
    extract::{Path, Query},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use serde::Deserialize;

use crate::api::response::{BehaviorSummary, Explainability};

#[derive(Deserialize)]
pub struct SummaryQuery {
    #[serde(default = "default_timeframe")]
    pub timeframe: String,
}

fn default_timeframe() -> String {
    "30d".to_owned()
}

/// Health: liveness.
pub async fn health() -> impl IntoResponse {
    (StatusCode::OK, "ok")
}

/// Readiness: dependencies (optional: check DB/Redis).
pub async fn ready() -> impl IntoResponse {
    (StatusCode::OK, "ready")
}

/// Prometheus metrics placeholder (Purpose §21). Wire metrics-exporter-prometheus or custom counters here.
pub async fn metrics() -> impl IntoResponse {
    (
        StatusCode::OK,
        [("Content-Type", "text/plain; charset=utf-8")],
        "# Paralens metrics (wire prometheus exporter here)\n# e.g. kafka_consumer_lag, rule_triggers_total\n",
    )
}

/// GET /entity/:address/summary?timeframe=24h|7d|30d
/// Returns behavior summary per Purpose §17. Stub: returns mock when no ClickHouse; cache key design for Redis.
pub async fn entity_summary(
    Path(address): Path<String>,
    Query(q): Query<SummaryQuery>,
) -> impl IntoResponse {
    let timeframe = &q.timeframe;
    let valid = ["24h", "7d", "30d"].contains(&timeframe.as_str());
    if !valid {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "timeframe must be 24h, 7d, or 30d"})),
        )
            .into_response();
    }
    let summary = BehaviorSummary {
        entity: address,
        timeframe: timeframe.clone(),
        risk_level: "Unknown".to_owned(),
        confidence: 0.0,
        tags: vec![],
        clusters: vec![],
        explainability: Explainability {
            rules: vec![],
            evidence: vec![],
        },
        cached: Some(false),
    };
    (StatusCode::OK, Json(summary)).into_response()
}

/// Build API router with middleware.
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/metrics", get(metrics))
        .route("/entity/:address/summary", get(entity_summary))
        .layer(axum::middleware::from_fn(
            crate::api::middleware::require_api_key,
        ))
        .layer(axum::middleware::from_fn(
            crate::api::middleware::rate_limit_middleware,
        ))
}
