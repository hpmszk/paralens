//! Machine-readable discovery: `/`, `/v1/capabilities`, `/v1/pricing`,
//! `/openapi.json`, `/AGENTS.md`, `/llms.txt`, `/.well-known/x402`.
//!
//! Everything here is built from [`crate::pricing::PRODUCTS`], the configured
//! payment options and the chains actually wired at startup, so an agent reads
//! what the server will do, not what a document hoped it would.

use std::sync::Arc;

use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::pricing::{self, Product, PRODUCTS};
use crate::recipients;
use crate::AppState;

pub const AGENTS_MD: &str = include_str!("../agent/AGENTS.md");
pub const LLMS_TXT: &str = include_str!("../agent/llms.txt");

/// Chains ParaLens knows about and what it can do on each.
struct ChainInfo {
    id: u64,
    name: &'static str,
}

const KNOWN_CHAINS: [ChainInfo; 5] = [
    ChainInfo {
        id: 1,
        name: "Ethereum",
    },
    ChainInfo {
        id: 8453,
        name: "Base",
    },
    ChainInfo {
        id: 42161,
        name: "Arbitrum One",
    },
    ChainInfo {
        id: 10,
        name: "OP Mainnet",
    },
    ChainInfo {
        id: 137,
        name: "Polygon PoS",
    },
];

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/", get(root))
        .route("/v1", get(root))
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/pricing", get(pricing_doc))
        .route("/openapi.json", get(openapi_doc))
        .route("/AGENTS.md", get(agents_md))
        .route("/llms.txt", get(llms_txt))
        .route("/.well-known/x402", get(well_known_x402))
}

fn public_url(state: &AppState) -> String {
    state.x402.as_ref().map_or_else(
        || "https://api.paralens.ai".into(),
        |c| c.public_url.clone(),
    )
}

fn product_status(
    state: &AppState,
    p: &Product,
    chain: u64,
) -> (&'static str, Option<&'static str>) {
    match p.id {
        "analyze_transaction" => match state.tx.get(&chain) {
            Some(a) if a.protocol_registry() => ("supported", None),
            Some(_) => (
                "partial",
                Some("structural classification only; named protocol attribution covers Ethereum"),
            ),
            None => (
                "unavailable",
                Some("no trace source configured on this deployment"),
            ),
        },
        _ => {
            if !crate::CHAINS.contains(&chain) {
                ("unsupported", None)
            } else if state.live.contains_key(&chain) {
                ("supported", None)
            } else {
                ("unavailable", Some("no RPC configured on this deployment"))
            }
        }
    }
}

/// The per-chain capability registry.
#[must_use]
pub fn chains(state: &AppState) -> Value {
    let rows: Vec<Value> = KNOWN_CHAINS
        .iter()
        .map(|c| {
            let ops: serde_json::Map<String, Value> = PRODUCTS
                .iter()
                .map(|p| {
                    let (status, note) = product_status(state, p, c.id);
                    let mut v = json!({"status": status});
                    if let Some(n) = note {
                        v["note"] = Value::String(n.into());
                    }
                    (p.id.to_string(), v)
                })
                .chain(std::iter::once((
                    "check_recipient".to_string(),
                    json!({"status": match (c.id, &state.twins_dir) {
                        (1, Some(_)) => "supported",
                        (1, None) => "unavailable",
                        _ => "unsupported",
                    }}),
                )))
                .collect();
            let any = ops
                .values()
                .any(|v| v["status"] != "unsupported" && v["status"] != "unavailable");
            json!({
                "chain_id": c.id,
                "caip2": format!("eip155:{}", c.id),
                "name": c.name,
                "supported": any,
                "operations": ops,
            })
        })
        .collect();
    Value::Array(rows)
}

fn payment_networks(state: &AppState) -> Value {
    state.x402.as_ref().map_or_else(
        || json!([]),
        |c| {
            Value::Array(
                c.options
                    .iter()
                    .map(|o| {
                        json!({
                            "network": o.network,
                            "asset": o.asset.to_checksum(None),
                            "asset_symbol": "USDC",
                            "decimals": pricing::USDC_DECIMALS,
                            "scheme": "exact",
                            "transfer_method": "eip3009",
                            "testnet": o.is_testnet(),
                        })
                    })
                    .collect(),
            )
        },
    )
}

fn price_rows() -> Value {
    Value::Array(
        PRODUCTS
            .iter()
            .map(|p| {
                json!({
                    "operation": p.id,
                    "method": p.method.as_str(),
                    "path": p.route,
                    "unit": p.unit,
                    "unit_price_usd": pricing::usd(p.unit_price_atomic),
                    "unit_price_atomic": p.unit_price_atomic.to_string(),
                    "max_units": p.max_units,
                    "max_price_usd": pricing::usd(p.unit_price_atomic * u64::from(p.max_units)),
                    "charged_when": "only after a 2xx response; failed requests are never settled",
                })
            })
            .collect(),
    )
}

async fn root(State(state): State<Arc<AppState>>) -> Json<Value> {
    let base = public_url(&state);
    Json(json!({
        "service": "ParaLens",
        "description": "On-chain intelligence for agents: what an EVM contract is and can do (verified or not), and what a transaction did, with the evidence for every claim. Pay per request with x402; no account or API key.",
        "api_version": "v1",
        "server_version": env!("CARGO_PKG_VERSION"),
        "payments": {
            "protocol": "x402",
            "x402Version": crate::x402::VERSION,
            "enabled": state.x402.is_some(),
            "networks": payment_networks(&state),
        },
        "links": {
            "agents": format!("{base}/AGENTS.md"),
            "llms_txt": format!("{base}/llms.txt"),
            "openapi": format!("{base}/openapi.json"),
            "capabilities": format!("{base}/v1/capabilities"),
            "pricing": format!("{base}/v1/pricing"),
            "x402_resources": format!("{base}/.well-known/x402"),
            "mcp": format!("{base}/mcp"),
            "health": format!("{base}/healthz"),
            "source": "https://github.com/hpmszk/paralens",
        },
        "operations": PRODUCTS.iter().map(|p| json!({
            "id": p.id,
            "method": p.method.as_str(),
            "path": p.route,
            "price_usd": pricing::usd(p.unit_price_atomic),
            "unit": p.unit,
            "description": p.description,
        })).collect::<Vec<_>>(),
        "free": [
            {"id": "check_recipient", "method": "GET", "path": recipients::ROUTE, "description": recipients::DESCRIPTION},
            {"method": "GET", "path": "/v1/feed/{chain}/{date}", "description": "Daily family feed of newly deployed contracts, when the pipeline has produced one"},
            {"method": "POST", "path": "/mcp", "description": "MCP (Streamable HTTP, stateless); paid tools take x402 in _meta"},
        ],
    }))
}

async fn capabilities(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "api_version": "v1",
        "chains": chains(&state),
        "operations": PRODUCTS.iter().map(|p| json!({
            "id": p.id,
            "method": p.method.as_str(),
            "path": p.route,
            "description": p.description,
            "input": input_doc(p),
            "output": output_doc(p),
            "price_usd": pricing::usd(p.unit_price_atomic),
            "unit": p.unit,
            "max_units": p.max_units,
            "processing": processing(p),
        })).collect::<Vec<_>>(),
        "free_operations": [{
            "id": "check_recipient",
            "method": "GET",
            "path": recipients::ROUTE,
            "description": recipients::DESCRIPTION,
            "input": {
                "chain": {"in": "path", "type": "integer", "enum": [1]},
                "wallet": {"in": "path", "type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"},
                "recipient": {"in": "path", "type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"},
            },
            "output": {
                "verdict": "planted_twin | genuine_but_copied | lookalike | not_flagged",
                "evidence": "[{twin, imitates, real_payment, forged_transfer}]",
                "coverage": "block and time the answer is good for",
            },
            "price_usd": "0",
        }],
        "not_supported": [
            "Wallet history, PnL and portfolio endpoints: the engine exists but is not served yet.",
            "Arbitrum, Optimism, Polygon and non-EVM chains: not tested, so not served.",
            "Pending (mempool) transactions: only mined transactions are analyzed.",
            "Attribution of addresses to people or organisations: never provided.",
        ],
        "guarantees": [
            "Every chain read is from an endpoint that reported the requested chain id (eth_chainId).",
            "Findings state their basis: observed in bytecode or trace, or inferred with a confidence.",
            "You are charged only for 2xx responses.",
        ],
    }))
}

fn input_doc(p: &Product) -> Value {
    match p.id {
        "explain_contract" => json!({
            "chain": {"in": "path", "type": "integer", "enum": crate::CHAINS},
            "address": {"in": "path", "type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"},
        }),
        "analyze_transaction" => json!({
            "chain": {"in": "path", "type": "integer", "enum": crate::CHAINS},
            "hash": {"in": "path", "type": "string", "pattern": "^0x[0-9a-fA-F]{64}$"},
        }),
        _ => json!({
            "body": {
                "chain_id": {"type": "integer", "enum": crate::CHAINS},
                "addresses": {"type": "array", "minItems": 1, "maxItems": p.max_units, "items": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"}},
            }
        }),
    }
}

fn output_doc(p: &Product) -> Value {
    match p.id {
        "explain_contract" => json!({
            "summary": "one-sentence answer",
            "findings": "[{family, basis (observed|inferred), confidence, evidence[]}]",
            "code": "selectors, interfaces, proxy target, metadata",
            "as_of_block": "finalized block the code was read at",
        }),
        "analyze_transaction" => json!({
            "report.classification": "intent_kind, intent_label, confidence, matched_rule",
            "report.steps": "ordered execution steps; inputs entered and outputs left the step's actor, which can be the pool; a swap's narrative reads sold → bought from the trader's side",
            "report.inventory_deltas": "per-address, per-asset balance changes",
            "report.economics": "fees and USD values where priced",
            "report.seal": "content hash binding the report to its inputs",
            "meta": "analyzed_at, engine, basis legend, limitations",
        }),
        _ => json!({"results": "[{address, ok, explanation | error}]"}),
    }
}

fn processing(p: &Product) -> Value {
    match p.id {
        "analyze_transaction" => {
            json!({"mode": "synchronous", "typical_seconds": "2-20", "timeout_seconds": 45})
        }
        "explain_contracts_batch" => {
            json!({"mode": "synchronous", "typical_seconds": "1-15", "timeout_seconds": 120})
        }
        _ => json!({"mode": "synchronous", "typical_seconds": "0.5-3", "timeout_seconds": 60}),
    }
}

async fn pricing_doc(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "currency": "USD",
        "settled_in": "USDC",
        "protocol": "x402 v2, scheme exact",
        "payments_enabled": state.x402.is_some(),
        "networks": payment_networks(&state),
        "pay_to": state.x402.as_ref().map(|c| c.pay_to.to_checksum(None)),
        "operations": price_rows(),
        "notes": [
            "The 402 response of each route carries the exact amount in atomic units; it always equals unit_price_atomic x units.",
            "Each payment is single-use: a settled authorization is refused if presented again.",
            "Requests that fail (4xx/5xx) are not settled, so not charged.",
        ],
    }))
}

async fn well_known_x402(State(state): State<Arc<AppState>>) -> Json<Value> {
    let base = public_url(&state);
    Json(json!({
        "x402Version": crate::x402::VERSION,
        "resources": PRODUCTS.iter().map(|p| json!({
            "resource": format!("{base}{}", p.route),
            "method": p.method.as_str(),
            "description": p.description,
            "mimeType": "application/json",
            "accepts": state.x402.as_ref().map(|c| c.accepts_for(p, 1)),
            "extensions": {"bazaar": crate::x402::bazaar(p)},
        })).collect::<Vec<_>>(),
    }))
}

async fn agents_md() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        AGENTS_MD,
    )
}

async fn llms_txt() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        LLMS_TXT,
    )
}

fn path_params(p: &Product) -> Vec<Value> {
    let chain = json!({"name": "chain", "in": "path", "required": true, "description": "EVM chain id", "schema": {"type": "integer", "enum": crate::CHAINS}});
    match p.id {
        "explain_contract" => vec![
            chain,
            json!({"name": "address", "in": "path", "required": true, "schema": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"}}),
        ],
        "analyze_transaction" => vec![
            chain,
            json!({"name": "hash", "in": "path", "required": true, "schema": {"type": "string", "pattern": "^0x[0-9a-fA-F]{64}$"}}),
        ],
        _ => vec![],
    }
}

fn error_response(desc: &str) -> Value {
    json!({"description": desc, "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}})
}

/// Decimal USD with six places, as x402scan's `x-payment-info` expects
/// (`10000` atomic USDC is `"0.010000"`).
fn usd_decimal(atomic: u64) -> String {
    format!("{}.{:06}", atomic / 1_000_000, atomic % 1_000_000)
}

/// `x-payment-info`: the price agents and directories read from OpenAPI. A
/// per-unit product is dynamic between one unit and its maximum.
fn payment_info(p: &Product) -> Value {
    let price = if p.max_units > 1 {
        json!({
            "mode": "dynamic",
            "currency": "USD",
            "min": usd_decimal(p.unit_price_atomic),
            "max": usd_decimal(p.unit_price_atomic * u64::from(p.max_units)),
        })
    } else {
        json!({"mode": "fixed", "currency": "USD", "amount": usd_decimal(p.unit_price_atomic)})
    };
    json!({"price": price, "protocols": [{"x402": {}}]})
}

fn operation(p: &Product) -> Value {
    let mut op = json!({
        "operationId": p.id,
        "summary": p.description,
        "x-price-usd": pricing::usd(p.unit_price_atomic),
        "x-price-unit": p.unit,
        "x-payment": "x402 v2 exact; send PAYMENT-SIGNATURE after a 402",
        "x-payment-info": payment_info(p),
        "parameters": path_params(p),
        "responses": {
            "200": {"description": "The result. PAYMENT-RESPONSE carries the settlement.", "headers": {"PAYMENT-RESPONSE": {"schema": {"type": "string"}, "description": "base64 JSON SettlementResponse"}}, "content": {"application/json": {"schema": {"type": "object"}}}},
            "400": error_response("Invalid input (never charged)"),
            "402": {"description": "Payment required. Body and PAYMENT-REQUIRED header (base64) carry the x402 PaymentRequired.", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/PaymentRequired"}}}},
            "404": error_response("Unknown chain, contract or transaction (never charged)"),
            "429": error_response("Rate limited"),
            "502": error_response("Upstream chain source or facilitator failed (never charged)"),
            "503": error_response("Busy or no source (never charged)"),
            "504": error_response("Timed out (never charged)"),
        },
    });
    if p.id == "explain_contracts_batch" {
        op["requestBody"] = json!({
            "required": true,
            "content": {"application/json": {"schema": {
                "type": "object",
                "required": ["chain_id", "addresses"],
                "properties": {
                    "chain_id": {"type": "integer", "enum": crate::CHAINS},
                    "addresses": {"type": "array", "minItems": 1, "maxItems": p.max_units, "items": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"}},
                },
            }}},
        });
    }
    op
}

/// The OpenAPI 3.1 document.
#[must_use]
pub fn openapi(base: &str) -> Value {
    let mut paths = serde_json::Map::new();
    for p in &PRODUCTS {
        let entry = paths
            .entry(p.route.to_string())
            .or_insert_with(|| json!({}));
        entry[p.method.as_str().to_ascii_lowercase()] = operation(p);
    }
    let free = |summary: &str| json!({"get": {"summary": summary, "responses": {"200": {"description": "OK"}}}});
    paths.insert(
        "/".into(),
        free("Service descriptor with links to everything below"),
    );
    paths.insert(
        "/v1/capabilities".into(),
        free("Operations, per-chain support and limitations"),
    );
    paths.insert("/v1/pricing".into(), free("Prices and payment networks"));
    paths.insert(
        "/.well-known/x402".into(),
        free("Paid resources with their x402 requirements"),
    );
    paths.insert("/AGENTS.md".into(), free("Instructions for agents"));
    paths.insert("/healthz".into(), free("Liveness"));
    paths.insert(
        "/readyz".into(),
        free("Readiness: chains, payments, free analysis slots"),
    );
    paths.insert(
        "/v1/feed/{chain}/{date}".into(),
        json!({"get": {"operationId": "get_feed", "summary": "Daily family feed (free)", "parameters": [
            {"name": "chain", "in": "path", "required": true, "schema": {"type": "integer"}},
            {"name": "date", "in": "path", "required": true, "schema": {"type": "string", "format": "date"}}
        ], "responses": {"200": {"description": "Feed"}, "404": error_response("No feed for that day")}}}),
    );
    let address = |name: &str, what: &str| json!({"name": name, "in": "path", "required": true, "description": what, "schema": {"type": "string", "pattern": "^0x[0-9a-fA-F]{40}$"}});
    paths.insert(
        recipients::ROUTE.into(),
        json!({"get": {"operationId": "check_recipient", "summary": recipients::DESCRIPTION, "parameters": [
            {"name": "chain", "in": "path", "required": true, "schema": {"type": "integer", "enum": [1]}},
            address("wallet", "The wallet that is about to pay"),
            address("recipient", "The address it is about to pay"),
        ], "responses": {
            "200": {"description": "The verdict with its evidence", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/RecipientCheck"}}}},
            "400": error_response("Invalid address"),
            "404": error_response("Chain not covered"),
            "429": error_response("Rate limited"),
            "503": error_response("Data is not up to date; not a clean result"),
        }}}),
    );
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "ParaLens API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "On-chain intelligence for agents, paid per request with x402. Start at GET / or /AGENTS.md.",
            "x-guidance": "Explain what an Ethereum (chain 1) or Base (chain 8453) contract does, verified or not: GET /v1/contracts/{chain}/{address}. Explain what a transaction did from its full call trace: GET /v1/transactions/{chain}/{hash}. Up to 25 contracts at once: POST /v1/contracts/batch with {\"chain_id\", \"addresses\"}. Each paid call first answers 402 with x402 v2 requirements (USDC on Base); retry with PAYMENT-SIGNATURE. Invalid input, unknown chains and upstream failures are never charged. Every finding states its basis (observed or inferred, with confidence) and carries checkable evidence. Free: GET /v1/recipients/1/{wallet}/{recipient} tells whether an address about to be paid is a planted lookalike (address poisoning); also GET /v1/capabilities, /v1/pricing, /v1/feed/{chain}/{date}. MCP: POST /mcp.",
        },
        "servers": [{"url": base}],
        "paths": paths,
        "components": {"schemas": {
            "Error": {"type": "object", "required": ["error"], "properties": {"error": {"type": "object", "required": ["code", "message"], "properties": {"code": {"type": "string"}, "message": {"type": "string"}}}}},
            "RecipientCheck": {"type": "object", "required": ["verdict", "summary", "coverage"], "properties": {
                "verdict": {"enum": ["planted_twin", "genuine_but_copied", "lookalike", "not_flagged"]},
                "summary": {"type": "string"},
                "evidence": {"type": "array", "items": {"type": "object"}},
                "coverage": {"type": "object"},
            }},
            "PaymentRequired": {"type": "object", "required": ["x402Version", "resource", "accepts"], "properties": {
                "x402Version": {"const": 2},
                "error": {"type": "string"},
                "resource": {"type": "object"},
                "accepts": {"type": "array", "items": {"type": "object", "required": ["scheme", "network", "amount", "asset", "payTo", "maxTimeoutSeconds"]}},
                "extensions": {"type": "object"},
            }},
        }},
    })
}

async fn openapi_doc(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(openapi(&public_url(&state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_md_quotes_the_prices_the_server_charges() {
        for p in &PRODUCTS {
            let price = format!("${}", pricing::usd(p.unit_price_atomic));
            assert!(
                AGENTS_MD.contains(&price) && AGENTS_MD.contains(p.route),
                "AGENTS.md must list {} at {price}",
                p.route
            );
        }
        assert!(AGENTS_MD.contains(recipients::ROUTE));
    }

    #[test]
    fn openapi_lists_every_paid_operation() {
        let doc = openapi("https://api.example");
        for p in &PRODUCTS {
            let op = &doc["paths"][p.route][p.method.as_str().to_ascii_lowercase()];
            assert_eq!(op["operationId"], p.id);
            assert_eq!(op["x-price-usd"], pricing::usd(p.unit_price_atomic));
            assert_eq!(op["x-payment-info"]["protocols"], json!([{"x402": {}}]));
            assert!(op["responses"]["402"].is_object());
        }
        assert!(doc["info"]["x-guidance"]
            .as_str()
            .is_some_and(|g| g.len() > 100));
    }

    #[test]
    fn openapi_prices_match_what_is_charged() {
        let doc = openapi("https://api.example");
        let info = |p: &Product| {
            doc["paths"][p.route][p.method.as_str().to_ascii_lowercase()]["x-payment-info"]["price"]
                .clone()
        };
        assert_eq!(
            info(&pricing::EXPLAIN_CONTRACT),
            json!({"mode": "fixed", "currency": "USD", "amount": "0.010000"})
        );
        assert_eq!(
            info(&pricing::ANALYZE_TRANSACTION),
            json!({"mode": "fixed", "currency": "USD", "amount": "0.020000"})
        );
        assert_eq!(
            info(&pricing::EXPLAIN_CONTRACTS_BATCH),
            json!({"mode": "dynamic", "currency": "USD", "min": "0.008000", "max": "0.200000"})
        );
    }
}
