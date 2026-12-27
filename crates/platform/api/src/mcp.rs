//! MCP over stateless Streamable HTTP (`POST /mcp`): protocol 2026-07-28, and
//! the `initialize`-based versions before it that most clients still speak.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};

use crate::pricing::{self, Product};
use crate::x402::{self, Charge, PayError};
use crate::{AppState, RequestId};

pub const PROTOCOL_VERSION: &str = "2026-07-28";
/// Versions that open with `initialize`, newest first. No session is needed:
/// every tool is a single request and response.
pub const LEGACY_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

const INSTRUCTIONS: &str = "ParaLens explains Ethereum (chain 1) and Base (chain 8453) contracts, verified or not, and analyzes transactions from their full call trace. Every finding states its basis (observed, or inferred with a confidence) and carries evidence you can check on chain. Findings never name people. check_recipient is free and tells whether an address about to be paid is a planted lookalike. Paid tools use x402: call without payment to get the PaymentRequired in structuredContent, then retry with the PaymentPayload in params._meta[\"x402/payment\"].";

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
            "name": "analyze_transaction",
            "title": "Analyze a transaction",
            "description": "What an Ethereum or Base transaction did: value movements, ordered execution steps, intent classification with confidence, protocols touched, fees and USD values where priced, from the full call trace. meta.basis says which fields are observed facts and which are heuristic.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chain_id": {"type": "integer", "enum": [1, 8453]},
                    "tx_hash": {"type": "string", "pattern": "^0x[0-9a-fA-F]{64}$"}
                },
                "required": ["chain_id", "tx_hash"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": true}
        },
        {
            "name": "check_recipient",
            "title": "Check an address before paying it",
            "description": crate::recipients::DESCRIPTION,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chain_id": {"type": "integer", "enum": [1]},
                    "wallet": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$", "description": "The wallet that is about to pay"},
                    "recipient": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$", "description": "The address it is about to pay"}
                },
                "required": ["chain_id", "wallet", "recipient"],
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

/// Tools with their prices, for `tools/list` when payments are on.
fn priced_tools(state: &AppState) -> Value {
    let mut tools = tools();
    if state.x402.is_some() {
        if let Some(arr) = tools.as_array_mut() {
            for t in arr {
                let name = t["name"].as_str().unwrap_or_default().to_string();
                if let Some(p) = pricing::PRODUCTS.iter().find(|p| p.id == name) {
                    t["_meta"] = json!({"x402/price": {"amount_usd": pricing::usd(p.unit_price_atomic), "asset": "USDC"}});
                }
            }
        }
    }
    tools
}

fn payment_required_result(state: &AppState, product: &Product, error: Option<&str>) -> Value {
    let Some(cfg) = state.x402.as_ref() else {
        return tool_result(Err("payments are not configured".into()));
    };
    let mut body = x402::payment_required_body(cfg, product, "/mcp", 1, error);
    let schema = tools()
        .as_array()
        .and_then(|a| a.iter().find(|t| t["name"] == product.id).cloned())
        .map(|t| t["inputSchema"].clone())
        .unwrap_or(Value::Null);
    body["extensions"] = json!({"bazaar": {"info": {"input": {"type": "mcp", "toolName": product.id, "inputSchema": schema, "transport": "streamable-http"}}}});
    json!({
        "resultType": "complete",
        "isError": true,
        "structuredContent": body,
        "content": [
            {"type": "text", "text": body.to_string()},
            {"type": "text", "text": format!(
                "{} costs ${} in USDC on Base, and this client did not attach an x402 payment. Nothing was charged. To pay from any MCP client, run the ParaLens bridge: https://paralens.ai/#install. check_recipient is free.",
                product.id, pricing::usd(product.unit_price_atomic))},
        ],
    })
}

/// Run a paid tool: x402 in `_meta["x402/payment"]`, settle after success.
async fn paid<F, Fut>(
    state: &AppState,
    product: &'static Product,
    params: &Value,
    request_id: &str,
    run: F,
) -> Value
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Value, String>>,
{
    let (Some(cfg), Some(facilitator)) = (state.x402.clone(), state.facilitator.clone()) else {
        return tool_result(run().await);
    };
    let Some(payload) = params.get("_meta").and_then(|m| m.get("x402/payment")) else {
        return payment_required_result(state, product, None);
    };
    let accepts = cfg.accepts_for(product, 1);
    let charge = Charge {
        product,
        resource: "/mcp",
        request_id,
    };
    let verified =
        match x402::verify(state, facilitator.as_ref(), payload, &accepts, &charge).await {
            Ok(v) => v,
            Err(PayError::Rejected(e)) => return payment_required_result(state, product, Some(&e)),
            Err(PayError::Facilitator) => return tool_result(Err(
                "facilitator_unavailable: payment verification is unavailable; nothing was charged"
                    .into(),
            )),
        };
    let out = match run().await {
        Ok(v) => v,
        Err(e) => {
            x402::not_charged(state, &verified, &charge, &e);
            return tool_result(Err(e));
        }
    };
    match x402::settle(state, facilitator.as_ref(), payload, &verified, &charge).await {
        Ok(s) => {
            let mut r = tool_result(Ok(out));
            r["_meta"] = json!({"x402/payment-response": s});
            r
        }
        Err(s) => {
            let reason = s
                .as_ref()
                .and_then(|s| s.error_reason.clone())
                .unwrap_or_else(|| "settlement failed".into());
            let mut r = payment_required_result(state, product, Some(&reason));
            if let Some(s) = s {
                r["_meta"] = json!({"x402/payment-response": s});
            }
            r
        }
    }
}

/// `POST /mcp`.
pub async fn post(
    State(state): State<Arc<AppState>>,
    request_id: Option<axum::Extension<RequestId>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request_id = request_id.map(|r| r.0 .0).unwrap_or_default();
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

    let meta_version = params
        .get("_meta")
        .and_then(|m| m.get(META_VERSION))
        .and_then(Value::as_str);
    let version = match header(&headers, "mcp-protocol-version") {
        Some(v) => v,
        // `initialize` carries its version in the body, and 2025-03-26 clients
        // never send the header.
        None if meta_version.is_none() => LEGACY_VERSIONS[2],
        None => {
            return rpc_error(
                StatusCode::BAD_REQUEST,
                &rid,
                HEADER_MISMATCH,
                "missing MCP-Protocol-Version header",
                None,
            )
        }
    };
    let legacy = LEGACY_VERSIONS.contains(&version) || method == "initialize";
    if !legacy && version != PROTOCOL_VERSION {
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &rid,
            UNSUPPORTED_VERSION,
            "unsupported protocol version",
            Some(json!({"supported": supported_versions(), "requested": version})),
        );
    }
    if let Some(meta) = meta_version {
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
    if !legacy && header(&headers, "mcp-method") != Some(method) {
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &rid,
            HEADER_MISMATCH,
            "Mcp-Method does not match the body",
            None,
        );
    }
    if !legacy && method == "tools/call" {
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
    let tool = if method == "tools/call" {
        const TOOLS: [&str; 4] = [
            "explain_contract",
            "analyze_transaction",
            "check_recipient",
            "get_feed",
        ];
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        TOOLS.into_iter().find(|t| *t == name).unwrap_or("unknown")
    } else {
        ""
    };
    state.metrics.inc(
        "paralens_mcp_requests_total",
        "MCP requests by method, tool and client family",
        &[
            ("method", &sanitize(method)),
            ("tool", tool),
            (
                "client",
                crate::analytics::client_family(header(&headers, "user-agent")),
            ),
        ],
    );

    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let agreed = LEGACY_VERSIONS
                .into_iter()
                .find(|v| Some(*v) == asked)
                .unwrap_or(LEGACY_VERSIONS[0]);
            result(
                &rid,
                json!({
                    "protocolVersion": agreed,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "paralens", "title": "ParaLens", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "server/discover" => result(
            &rid,
            json!({
                "resultType": "complete",
                "supportedVersions": supported_versions(),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "paralens", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
                "ttlMs": 3_600_000,
                "cacheScope": "public"
            }),
        ),
        "tools/list" => result(
            &rid,
            json!({"resultType": "complete", "tools": priced_tools(&state), "ttlMs": 3_600_000, "cacheScope": "public"}),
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
                    let out = paid(
                        &state,
                        &pricing::EXPLAIN_CONTRACT,
                        &params,
                        &request_id,
                        || async {
                            crate::explain_for(&state, chain, address)
                                .await
                                .map(|e| serde_json::to_value(e).unwrap_or_default())
                                .map_err(|e| format!("{}: {}", e.code, e.message))
                        },
                    )
                    .await;
                    result(&rid, out)
                }
                "analyze_transaction" => {
                    let (Some(chain), Some(hash)) =
                        (chain, args.get("tx_hash").and_then(Value::as_str))
                    else {
                        return rpc_error(
                            StatusCode::OK,
                            &rid,
                            INVALID_PARAMS,
                            "chain_id and tx_hash are required",
                            None,
                        );
                    };
                    let out = paid(
                        &state,
                        &pricing::ANALYZE_TRANSACTION,
                        &params,
                        &request_id,
                        || async {
                            crate::transactions::analyze_for(&state, chain, hash)
                                .await
                                .map_err(|e| format!("{}: {}", e.code, e.message))
                        },
                    )
                    .await;
                    result(&rid, out)
                }
                "check_recipient" => {
                    let text = |k: &str| args.get(k).and_then(Value::as_str);
                    let (Some(chain), Some(wallet), Some(recipient)) =
                        (chain, text("wallet"), text("recipient"))
                    else {
                        return rpc_error(
                            StatusCode::OK,
                            &rid,
                            INVALID_PARAMS,
                            "chain_id, wallet and recipient are required",
                            None,
                        );
                    };
                    let out = crate::recipients::check(&state, chain, wallet, recipient)
                        .await
                        .map_err(|e| format!("{}: {}", e.code, e.message));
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
        // Before 2026-07-28 an HTTP 404 means "session expired", so clients
        // would reconnect instead of reading the error.
        _ => rpc_error(
            if legacy {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            },
            &rid,
            METHOD_NOT_FOUND,
            "method not found",
            None,
        ),
    }
}

fn supported_versions() -> Vec<&'static str> {
    std::iter::once(PROTOCOL_VERSION)
        .chain(LEGACY_VERSIONS)
        .collect()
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
