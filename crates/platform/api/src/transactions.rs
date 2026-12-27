//! Transaction analysis. The engine lives behind [`TxAnalyzer`] so this crate
//! does not depend on it: the binary plugs `paralens_txn` in, tests plug a fake.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use alloy_primitives::B256;
use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use crate::{api_error, ApiError, AppState};

/// Longest a single analysis may run; under the 180 s the payment allows.
pub const ANALYSIS_TIMEOUT: Duration = Duration::from_secs(45);

/// Why an analysis produced nothing.
#[derive(Debug, Clone)]
pub enum TxError {
    /// The chain has no such transaction.
    NotFound,
    /// A data source failed; the message carries no URLs or keys.
    Upstream(String),
}

/// Analyzes one transaction on one chain.
#[async_trait]
pub trait TxAnalyzer: Send + Sync {
    /// The engine's report for `hash`.
    ///
    /// # Errors
    /// [`TxError`].
    async fn analyze(&self, hash: B256) -> Result<Value, TxError>;

    /// Engine name and version, e.g. `paralens-txn 0.1.0`.
    fn engine(&self) -> String;

    /// Whether named protocol attribution is available on this chain, or only
    /// structural classification.
    fn protocol_registry(&self) -> bool;

    /// Further limitations to state on every response from this chain.
    fn extra_limitations(&self) -> Vec<&'static str> {
        Vec::new()
    }
}

fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Civil-from-days (Howard Hinnant), UTC.
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// What every transaction response says about how to read it.
fn basis_legend() -> Value {
    json!({
        "observed": "tx, execution, inventory_deltas and steps[].inputs/outputs are read from the receipt and the full call trace (debug_traceTransaction); they are on-chain facts.",
        "deterministic": "motifs and steps are rule-based interpretations of the observed movements; matched_rule and rule_version name the rule.",
        "heuristic": "classification.intent_kind and the confidence fields are heuristic; read confidence before acting on them.",
        "derived": "economics in USD uses on-chain pool or oracle prices at the transaction's block when available; missing prices are left empty, never guessed.",
        "seal": "seal.output_hash binds the report to its inputs; the same inputs and engine version reproduce it."
    })
}

/// The analysis for one transaction (shared by REST and MCP).
///
/// # Errors
/// 404 unknown chain or transaction, 400 bad hash, 503 busy, 504 timeout, 502 upstream.
pub async fn analyze_for(state: &AppState, chain: u64, hash: &str) -> Result<Value, ApiError> {
    let Some(analyzer) = state.tx.get(&chain).cloned() else {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "unsupported_chain",
            format!(
                "transaction analysis is not available on chain {chain}; GET /v1/capabilities lists chains"
            ),
        ));
    };
    let hash: B256 = hash
        .strip_prefix("0x")
        .filter(|h| h.len() == 64)
        .and_then(|_| hash.parse().ok())
        .ok_or_else(|| {
            api_error(
                StatusCode::BAD_REQUEST,
                "invalid_tx_hash",
                "hash must be 0x followed by 64 hex digits",
            )
        })?;
    let Ok(_permit) = Arc::clone(&state.tx_slots).try_acquire_owned() else {
        return Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "all analysis slots are in use; retry in a few seconds (nothing was charged)",
        ));
    };
    let started = std::time::Instant::now();
    let report = match tokio::time::timeout(ANALYSIS_TIMEOUT, analyzer.analyze(hash)).await {
        Err(_) => {
            return Err(api_error(
                StatusCode::GATEWAY_TIMEOUT,
                "analysis_timeout",
                "the analysis took longer than 45 s, usually because the trace source is at its rate limit; nothing was charged, retry in 30 s",
            ))
        }
        Ok(Err(TxError::NotFound)) => {
            return Err(api_error(
                StatusCode::NOT_FOUND,
                "tx_not_found",
                format!("no transaction {hash} on chain {chain}"),
            ))
        }
        Ok(Err(TxError::Upstream(e))) => {
            tracing::warn!(chain, error = %e, "transaction analysis failed");
            return Err(api_error(
                StatusCode::BAD_GATEWAY,
                "chain_unavailable",
                "the trace source failed; nothing was charged, retry later",
            ));
        }
        Ok(Ok(r)) => r,
    };
    state.metrics.inc_by(
        "paralens_tx_analysis_seconds_total",
        "Time spent in transaction analysis",
        &[("chain", &chain.to_string())],
        started.elapsed().as_secs_f64(),
    );
    let mut limitations = vec![
        "Prices and USD values are estimates from on-chain sources at the transaction's block; assets without a price are left unvalued.",
        "Arbitrage, MEV and liquidation labels are heuristic and transaction-local: they say nothing about the actor's other transactions.",
    ];
    if !analyzer.protocol_registry() {
        limitations.push(
            "Named protocol attribution is not available on this chain: steps are classified structurally (swap, transfer, liquidity) without naming the venue.",
        );
    }
    limitations.extend(analyzer.extra_limitations());
    Ok(json!({
        "chain_id": chain,
        "tx_hash": format!("{hash}"),
        "block_number": report.get("tx").and_then(|t| t.get("block_number")).cloned().unwrap_or(Value::Null),
        "report": report,
        "meta": {
            "analyzed_at": now_rfc3339(),
            "engine": analyzer.engine(),
            "api_version": "v1",
            "source": "full call trace and receipt from an archive RPC that reports this chain id",
            "basis": basis_legend(),
            "limitations": limitations,
        },
    }))
}

/// `GET /v1/transactions/{chain}/{hash}`.
pub async fn get_transaction(
    State(state): State<Arc<AppState>>,
    Path((chain, hash)): Path<(u64, String)>,
) -> Result<Json<Value>, ApiError> {
    analyze_for(&state, chain, &hash).await.map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_rfc3339_utc() {
        let t = now_rfc3339();
        assert_eq!(t.len(), 20, "{t}");
        assert!(t.starts_with("20") && t.ends_with('Z'));
    }
}
