//! MCP, protocol 2026-07-28, stateless Streamable HTTP (`POST /mcp`).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};

use crate::AppState;

pub const PROTOCOL_VERSION: &str = "2026-07-28";
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;

fn rpc_error(
    status: StatusCode,
    id: &Value,
    code: i64,
    message: &str,
    data: Option<Value>,
) -> Response {
    let mut err = json!({"code": code, "message": message});
    if let Some(d) = data {
        err["data"] = d;
    }
    (
        status,
        axum::Json(json!({"jsonrpc": "2.0", "id": id, "error": err})),
    )
        .into_response()
}

fn result(id: &Value, result: Value) -> Response {
    (
        StatusCode::OK,
        axum::Json(json!({"jsonrpc": "2.0", "id": id, "result": result})),
    )
        .into_response()
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// Tools, in a fixed order.
#[must_use]
pub fn tools() -> Value {
    json!([
        {
            "name": "explain_contract",
            "title": "Explain a contract",
            "description": "What an Ethereum or Base contract is, with the bytecode and transaction evidence for each claim. Works for unverified contracts. Findings state whether they were observed in bytecode or inferred from behaviour, and never name people.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chain_id": {"type": "integer", "enum": [1, 8453]},
                    "address": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"}
                },
                "required": ["chain_id", "address"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": true}
        },
        {
            "name": "get_feed",
            "title": "Daily family feed",
            "description": "One UTC day's newly deployed contracts on a chain, grouped by code shape, with the findings for each group.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chain_id": {"type": "integer", "enum": [1, 8453]},
                    "date": {"type": "string", "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}$"}
                },
                "required": ["chain_id", "date"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }
    ])
}

fn tool_result(value: Result<Value, String>) -> Value {
    match value {
        Ok(v) => json!({
            "resultType": "complete",
            "content": [{"type": "text", "text": serde_json::to_string(&v).unwrap_or_default()}],
            "structuredContent": v,
            "isError": false
        }),
        Err(e) => json!({
            "resultType": "complete",
            "content": [{"type": "text", "text": e}],
            "isError": true
        }),
    }
}

/// `POST /mcp`.
pub async fn post(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(origin) = header(&headers, "origin") {
        if !state.allowed_origins.iter().any(|o| o == origin) {
            return crate::error(
                StatusCode::FORBIDDEN,
                "forbidden_origin",
                "Origin is not allowed",
            );
        }
    }
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return rpc_error(
                StatusCode::BAD_REQUEST,
                &Value::Null,
                PARSE_ERROR,
                "parse error",
                None,
            )
        }
    };
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &Value::Null,
            INVALID_REQUEST,
            "expected one JSON-RPC request or notification",
            None,
        );
    };
    let id = msg.get("id").cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let rid = id.clone().unwrap_or(Value::Null);

    let Some(version) = header(&headers, "mcp-protocol-version") else {
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &rid,
            HEADER_MISMATCH,
            "missing MCP-Protocol-Version header",
            None,
        );
    };
    if version != PROTOCOL_VERSION {
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &rid,
            UNSUPPORTED_VERSION,
            "unsupported protocol version",
            Some(json!({"supported": [PROTOCOL_VERSION], "requested": version})),
        );
    }
    if let Some(meta) = params
        .get("_meta")
        .and_then(|m| m.get(META_VERSION))
        .and_then(Value::as_str)
    {
        if meta != version {
            return rpc_error(
                StatusCode::BAD_REQUEST,
                &rid,
                HEADER_MISMATCH,
                "MCP-Protocol-Version does not match _meta",
                None,
            );
        }
    }
    if header(&headers, "mcp-method") != Some(method) {
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &rid,
            HEADER_MISMATCH,
            "Mcp-Method does not match the body",
            None,
        );
    }
    if method == "tools/call" {
        let name = params.get("name").and_then(Value::as_str);
        if name.is_none() || header(&headers, "mcp-name") != name {
            return rpc_error(
                StatusCode::BAD_REQUEST,
                &rid,
                HEADER_MISMATCH,
                "Mcp-Name does not match params.name",
                None,
            );
        }
    }
    if id.is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    state.metrics.inc(
        "paralens_mcp_requests_total",
        "MCP requests by method",
        &[("method", &sanitize(method))],
    );

    match method {
        "server/discover" => result(
            &rid,
            json!({
                "resultType": "complete",
                "supportedVersions": [PROTOCOL_VERSION],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "paralens", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "ParaLens explains Ethereum (chain 1) and Base (chain 8453) contracts, verified or not. Every finding states its basis (observed in bytecode, or inferred with a confidence) and carries evidence you can check on chain. Findings never name people.",
                "ttlMs": 3_600_000,
                "cacheScope": "public"
            }),
        ),
        "tools/list" => result(
            &rid,
            json!({"resultType": "complete", "tools": tools(), "ttlMs": 3_600_000, "cacheScope": "public"}),
        ),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let chain = args.get("chain_id").and_then(Value::as_u64);
            match name {
                "explain_contract" => {
                    let (Some(chain), Some(address)) =
                        (chain, args.get("address").and_then(Value::as_str))
                    else {
                        return rpc_error(
                            StatusCode::OK,
                            &rid,
                            INVALID_PARAMS,
                            "chain_id and address are required",
                            None,
                        );
                    };
                    let out = crate::explain_for(&state, chain, address)
                        .await
                        .map(|e| serde_json::to_value(e).unwrap_or_default())
                        .map_err(|e| e.message);
                    result(&rid, tool_result(out))
                }
                "get_feed" => {
                    let (Some(chain), Some(date)) =
                        (chain, args.get("date").and_then(Value::as_str))
                    else {
                        return rpc_error(
                            StatusCode::OK,
                            &rid,
                            INVALID_PARAMS,
                            "chain_id and date are required",
                            None,
                        );
                    };
                    let out = crate::feed_for(&state, chain, date)
                        .map(|f| serde_json::to_value(f).unwrap_or_default())
                        .map_err(|e| e.message);
                    result(&rid, tool_result(out))
                }
                _ => rpc_error(
                    StatusCode::OK,
                    &rid,
                    INVALID_PARAMS,
                    &format!("unknown tool {name:?}"),
                    None,
                ),
            }
        }
        "ping" => result(&rid, json!({"resultType": "complete"})),
        _ => rpc_error(
            StatusCode::NOT_FOUND,
            &rid,
            METHOD_NOT_FOUND,
            "method not found",
            None,
        ),
    }
}

fn sanitize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '/' || *c == '_')
        .collect()
}

/// `GET` and `DELETE /mcp`: no sessions and no server-initiated streams.
pub async fn not_allowed() -> Response {
    StatusCode::METHOD_NOT_ALLOWED.into_response()
}
