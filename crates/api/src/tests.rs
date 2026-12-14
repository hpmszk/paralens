use std::sync::atomic::{AtomicUsize, Ordering};

use alloy_primitives::Bytes;
use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{Request as HttpRequest, StatusCode};
use base64::Engine as _;
use serde_json::{json, Value};
use tower::ServiceExt as _;

use super::*;
use crate::x402::{Requirements, SettleResponse, VerifyResponse};

/// A solc-style ERC-20 dispatcher.
fn erc20_code() -> Bytes {
    let mut code = vec![0x60, 0x00, 0x35, 0x60, 0xe0, 0x1c];
    for sig in paralens_bytecode::Interface::Erc20.signatures() {
        code.push(0x80);
        code.push(0x63);
        code.extend(paralens_bytecode::Selector::of(sig).0);
        code.extend([0x14, 0x61, 0x01, 0x00, 0x57]);
    }
    code.push(0x00);
    Bytes::from(code)
}

struct FakeChain(Bytes);

#[async_trait]
impl LiveCode for FakeChain {
    async fn finalized_code(&self, _address: Address) -> Result<(u64, Bytes), String> {
        Ok((1234, self.0.clone()))
    }
    async fn code_at(&self, _address: Address, _block: u64) -> Result<Bytes, String> {
        Ok(erc20_code())
    }
}

#[derive(Default)]
struct FakeFacilitator {
    valid: bool,
    settle_ok: bool,
    verifies: AtomicUsize,
    settles: AtomicUsize,
}

#[async_trait]
impl Facilitator for FakeFacilitator {
    async fn verify(&self, _p: &Value, _r: &Requirements) -> Result<VerifyResponse, String> {
        self.verifies.fetch_add(1, Ordering::SeqCst);
        Ok(VerifyResponse {
            is_valid: self.valid,
            invalid_reason: (!self.valid).then(|| "insufficient_funds".into()),
            payer: Some("0x2222222222222222222222222222222222222222".into()),
        })
    }
    async fn settle(&self, _p: &Value, _r: &Requirements) -> Result<SettleResponse, String> {
        self.settles.fetch_add(1, Ordering::SeqCst);
        Ok(SettleResponse {
            success: self.settle_ok,
            error_reason: (!self.settle_ok).then(|| "transaction_failed".into()),
            payer: None,
            transaction: if self.settle_ok {
                "0xabc".into()
            } else {
                String::new()
            },
            network: x402::BASE_MAINNET.into(),
        })
    }
}

fn state(dir: &std::path::Path) -> AppState {
    let mut s = AppState::new(dir.to_path_buf(), FindingsIndex::default(), Registry::new());
    s.live.insert(1, Arc::new(FakeChain(erc20_code())));
    s.allowed_origins = vec!["https://app.paralens.ai".into()];
    s
}

async fn send(app: &Router, req: HttpRequest<Body>) -> (StatusCode, axum::http::HeaderMap, Value) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, body)
}

fn get(path: &str) -> HttpRequest<Body> {
    HttpRequest::get(path).body(Body::empty()).unwrap()
}

const TOKEN: &str = "/v1/contracts/1/0x7070707070707070707070707070707070707070";

#[tokio::test]
async fn rest_explains_a_contract_live() {
    let dir = tempfile::tempdir().unwrap();
    let app = router(Arc::new(state(dir.path())));
    let (status, _, body) = send(&app, get(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["as_of_block"], 1234);
    assert_eq!(body["findings"][0]["family"], "erc20_token");
    assert_eq!(body["producers"][0]["source"], "live");
    assert!(
        body["summary"]
            .as_str()
            .unwrap()
            .starts_with("ERC-20 token (observed"),
        "{}",
        body["summary"]
    );
    let transfer = body["code"]["functions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["selector"] == "0xa9059cbb")
        .unwrap();
    assert_eq!(transfer["signature"], "transfer(address,uint256)");
}

#[tokio::test]
async fn rest_errors_are_typed() {
    let dir = tempfile::tempdir().unwrap();
    let app = router(Arc::new(state(dir.path())));
    let (s, _, b) = send(
        &app,
        get("/v1/contracts/10/0x7070707070707070707070707070707070707070"),
    )
    .await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("unknown_chain"))
    );
    let (s, _, b) = send(&app, get("/v1/contracts/1/0x70")).await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_address"))
    );
    let (s, _, b) = send(
        &app,
        get("/v1/contracts/8453/0x7070707070707070707070707070707070707070"),
    )
    .await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("no_source"))
    );
    let (s, _, b) = send(&app, get("/v1/feed/1/2026-12-12")).await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("no_feed"))
    );
    let (s, _, b) = send(&app, get("/v1/feed/1/2026-13-12")).await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_date"))
    );
    let (s, _, _) = send(&app, get("/healthz")).await;
    assert_eq!(s, StatusCode::OK);
}

fn mcp(body: &Value, method: &str, name: Option<&str>) -> HttpRequest<Body> {
    let mut b = HttpRequest::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", mcp::PROTOCOL_VERSION)
        .header("Mcp-Method", method);
    if let Some(n) = name {
        b = b.header("Mcp-Name", n);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

fn meta() -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": mcp::PROTOCOL_VERSION, "io.modelcontextprotocol/clientCapabilities": {}})
}

#[tokio::test]
async fn mcp_discover_list_and_call() {
    let dir = tempfile::tempdir().unwrap();
    let app = router(Arc::new(state(dir.path())));

    let (s, _, b) = send(
        &app,
        mcp(
            &json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":meta()}}),
            "server/discover",
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        b["result"]["supportedVersions"],
        json!([mcp::PROTOCOL_VERSION])
    );
    assert_eq!(b["result"]["resultType"], "complete");
    assert!(b["result"]["ttlMs"].is_number() && b["result"]["cacheScope"] == "public");

    let (_, _, b) = send(
        &app,
        mcp(
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":meta()}}),
            "tools/list",
            None,
        ),
    )
    .await;
    let names: Vec<&str> = b["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["explain_contract", "get_feed"]);

    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"_meta":meta(),"name":"explain_contract","arguments":{"chain_id":1,"address":"0x7070707070707070707070707070707070707070"}}});
    let (s, _, b) = send(&app, mcp(&call, "tools/call", Some("explain_contract"))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["result"]["isError"], false);
    assert_eq!(
        b["result"]["structuredContent"]["findings"][0]["family"],
        "erc20_token"
    );

    // A tool failure is a result with isError, not a protocol error.
    let call = json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"_meta":meta(),"name":"get_feed","arguments":{"chain_id":1,"date":"2026-12-12"}}});
    let (_, _, b) = send(&app, mcp(&call, "tools/call", Some("get_feed"))).await;
    assert_eq!(b["result"]["isError"], true);
    // An unknown tool is -32602.
    let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"_meta":meta(),"name":"nope","arguments":{}}});
    let (_, _, b) = send(&app, mcp(&call, "tools/call", Some("nope"))).await;
    assert_eq!(b["error"]["code"], -32602);
}

#[tokio::test]
async fn mcp_transport_rules() {
    let dir = tempfile::tempdir().unwrap();
    let app = router(Arc::new(state(dir.path())));
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":meta()}});

    // Mcp-Method mismatch.
    let (s, _, b) = send(&app, mcp(&list, "server/discover", None)).await;
    assert_eq!(
        (s, b["error"]["code"].as_i64()),
        (StatusCode::BAD_REQUEST, Some(-32020))
    );
    // Mcp-Name mismatch.
    let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"_meta":meta(),"name":"get_feed","arguments":{}}});
    let (s, _, b) = send(&app, mcp(&call, "tools/call", Some("explain_contract"))).await;
    assert_eq!(
        (s, b["error"]["code"].as_i64()),
        (StatusCode::BAD_REQUEST, Some(-32020))
    );
    // Unsupported version.
    let mut req = mcp(&list, "tools/list", None);
    req.headers_mut()
        .insert("MCP-Protocol-Version", "2025-06-18".parse().unwrap());
    let (s, _, b) = send(&app, req).await;
    assert_eq!(
        (s, b["error"]["code"].as_i64()),
        (StatusCode::BAD_REQUEST, Some(-32022))
    );
    assert_eq!(
        b["error"]["data"]["supported"],
        json!([mcp::PROTOCOL_VERSION])
    );
    // _meta disagreeing with the header.
    let bad = json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2025-11-25"}}});
    let (s, _, b) = send(&app, mcp(&bad, "tools/list", None)).await;
    assert_eq!(
        (s, b["error"]["code"].as_i64()),
        (StatusCode::BAD_REQUEST, Some(-32020))
    );
    // Unknown method.
    let unknown =
        json!({"jsonrpc":"2.0","id":1,"method":"resources/list","params":{"_meta":meta()}});
    let (s, _, b) = send(&app, mcp(&unknown, "resources/list", None)).await;
    assert_eq!(
        (s, b["error"]["code"].as_i64()),
        (StatusCode::NOT_FOUND, Some(-32601))
    );
    // Notification.
    let note =
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"_meta":meta()}});
    let (s, _, _) = send(&app, mcp(&note, "notifications/cancelled", None)).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    // GET and a foreign Origin.
    let (s, _, _) = send(&app, get("/mcp")).await;
    assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED);
    let mut req = mcp(&list, "tools/list", None);
    req.headers_mut()
        .insert("origin", "https://evil.example".parse().unwrap());
    let (s, _, _) = send(&app, req).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let mut req = mcp(&list, "tools/list", None);
    req.headers_mut()
        .insert("origin", "https://app.paralens.ai".parse().unwrap());
    let (s, _, _) = send(&app, req).await;
    assert_eq!(s, StatusCode::OK);
}

fn paid_state(dir: &std::path::Path, f: FakeFacilitator) -> (Arc<AppState>, Arc<FakeFacilitator>) {
    let mut s = state(dir);
    let cfg = X402Config::base_mainnet(Address::repeat_byte(0x11), "10000", "https://api.example");
    s.x402 = Some(cfg);
    let f = Arc::new(f);
    s.facilitator = Some(f.clone());
    (Arc::new(s), f)
}

fn paid_request(path: &str, payload: &Value) -> HttpRequest<Body> {
    let header = base64::engine::general_purpose::STANDARD.encode(payload.to_string());
    HttpRequest::get(path)
        .header("PAYMENT-SIGNATURE", header)
        .body(Body::empty())
        .unwrap()
}

fn decode(h: &axum::http::HeaderValue) -> Value {
    serde_json::from_slice(
        &base64::engine::general_purpose::STANDARD
            .decode(h.as_bytes())
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn x402_requires_verifies_serves_then_settles() {
    let dir = tempfile::tempdir().unwrap();
    let (st, fac) = paid_state(
        dir.path(),
        FakeFacilitator {
            valid: true,
            settle_ok: true,
            ..Default::default()
        },
    );
    let app = router(st.clone());

    let (s, h, b) = send(&app, get(TOKEN)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    let required = decode(h.get("PAYMENT-REQUIRED").unwrap());
    assert_eq!(required, b);
    assert_eq!(
        required["resource"]["url"],
        format!("https://api.example{TOKEN}")
    );
    assert_eq!(
        required["accepts"][0]["asset"],
        "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913"
    );

    let req = st.x402.as_ref().unwrap().requirements();
    let (s, h, b) = send(&app, paid_request(TOKEN, &x402::good_payload(&req))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["findings"][0]["family"], "erc20_token");
    assert_eq!(
        decode(h.get("PAYMENT-RESPONSE").unwrap())["transaction"],
        "0xabc"
    );
    assert_eq!(
        (
            fac.verifies.load(Ordering::SeqCst),
            fac.settles.load(Ordering::SeqCst)
        ),
        (1, 1)
    );

    // Free routes stay free.
    let (s, _, _) = send(&app, get("/healthz")).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn x402_never_charges_for_failures() {
    let dir = tempfile::tempdir().unwrap();
    // A mismatched payload never reaches the facilitator.
    let (st, fac) = paid_state(
        dir.path(),
        FakeFacilitator {
            valid: true,
            settle_ok: true,
            ..Default::default()
        },
    );
    let app = router(st.clone());
    let mut payload = x402::good_payload(&st.x402.as_ref().unwrap().requirements());
    payload["accepted"]["amount"] = json!("1");
    let (s, _, b) = send(&app, paid_request(TOKEN, &payload)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert!(b["error"].as_str().unwrap().contains("amount"));
    assert_eq!(fac.verifies.load(Ordering::SeqCst), 0);

    // A failed response (bad address) is not settled.
    let good = x402::good_payload(&st.x402.as_ref().unwrap().requirements());
    let (s, _, _) = send(&app, paid_request("/v1/contracts/1/0x70", &good)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(fac.settles.load(Ordering::SeqCst), 0);

    // Verify says no: 402, nothing served, nothing settled.
    let (st, fac) = paid_state(
        dir.path(),
        FakeFacilitator {
            valid: false,
            settle_ok: true,
            ..Default::default()
        },
    );
    let (s, _, b) = send(&router(st), paid_request(TOKEN, &good)).await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::PAYMENT_REQUIRED, Some("insufficient_funds"))
    );
    assert_eq!(fac.settles.load(Ordering::SeqCst), 0);

    // Settle fails: the body is withheld.
    let (st, _) = paid_state(
        dir.path(),
        FakeFacilitator {
            valid: true,
            settle_ok: false,
            ..Default::default()
        },
    );
    let (s, h, b) = send(&router(st), paid_request(TOKEN, &good)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert!(
        b.get("findings").is_none(),
        "explanation must not leak: {b}"
    );
    assert_eq!(decode(h.get("PAYMENT-RESPONSE").unwrap())["success"], false);
}

#[tokio::test]
async fn stored_findings_are_served_side_by_side() {
    use paralens_findings::{Basis, Evidence, Family, Finding, Producer};
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    let subject = Subject {
        chain_id: 1,
        address: Address::repeat_byte(0x70),
    };
    let analysis = paralens_bytecode::analyze(&erc20_code());
    s.index
        .insert(paralens_classify::rules::classify_analysis(subject, &analysis, 10).unwrap());
    s.index.insert(
        Finding::new(
            subject,
            Family::Drainer,
            Basis::Inferred {
                confidence: paralens_findings::Confidence::from_bp(5000).unwrap(),
            },
            vec![Evidence::Bytecode {
                code_hash: analysis.code_hash,
                detail: "x".into(),
            }],
            Producer {
                job: "classify.behaviour".into(),
                version: "0.1.0".into(),
            },
            20,
        )
        .unwrap(),
    );
    let app = router(Arc::new(s));
    let (_, _, b) = send(&app, get(TOKEN)).await;
    let families: Vec<&str> = b["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["family"].as_str().unwrap())
        .collect();
    assert_eq!(
        families,
        ["erc20_token", "drainer"],
        "disagreeing jobs are not merged"
    );
    assert!(b["producers"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["source"] == "stored"));
    assert!(b["summary"].as_str().unwrap().contains("confidence 50%"));
}

#[tokio::test]
async fn a_clone_is_explained_through_its_implementation() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    let clone = paralens_bytecode::parse_hex(
        "363d3d373d3d3d363d73bebebebebebebebebebebebebebebebebebebebe5af43d82803e903d91602b57fd5bf3",
    )
    .unwrap();
    s.live.insert(1, Arc::new(FakeChain(Bytes::from(clone))));
    let app = router(Arc::new(s));
    let (status, _, b) = send(&app, get(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{b}");
    assert_eq!(b["findings"][0]["family"], "erc20_token", "{b}");
    assert_eq!(b["findings"][0]["evidence"].as_array().unwrap().len(), 2);
    assert_eq!(
        b["code"]["implementation"]["address"],
        "0xbebebebebebebebebebebebebebebebebebebebe"
    );
    assert!(b["summary"].as_str().unwrap().contains("clone"), "{b}");
}

#[tokio::test]
async fn a_behaviour_finding_does_not_hide_the_structural_answer() {
    use paralens_findings::{Basis, Evidence, Family, Finding, Producer};
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    let subject = Subject {
        chain_id: 1,
        address: Address::repeat_byte(0x70),
    };
    let analysis = paralens_bytecode::analyze(&erc20_code());
    s.index.insert(
        Finding::new(
            subject,
            Family::Drainer,
            Basis::Inferred {
                confidence: paralens_findings::Confidence::from_bp(5000).unwrap(),
            },
            vec![Evidence::Bytecode {
                code_hash: analysis.code_hash,
                detail: "x".into(),
            }],
            Producer {
                job: "classify.behaviour".into(),
                version: "0.1.0".into(),
            },
            20,
        )
        .unwrap(),
    );
    let app = router(Arc::new(s));
    let (_, _, b) = send(&app, get(TOKEN)).await;
    let families: Vec<&str> = b["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["family"].as_str().unwrap())
        .collect();
    assert_eq!(families, ["erc20_token", "drainer"], "{b}");
    let sources: Vec<&str> = b["producers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["source"].as_str().unwrap())
        .collect();
    assert_eq!(sources, ["stored", "live"]);
}

#[test]
fn the_summary_says_what_the_code_can_do_and_that_access_is_unchecked() {
    let mut code = erc20_code().to_vec();
    code.pop();
    for sig in ["pause()", "mint(address,uint256)"] {
        code.extend([0x80, 0x63]);
        code.extend(paralens_bytecode::Selector::of(sig).0);
        code.extend([0x14, 0x61, 0x01, 0x00, 0x57]);
    }
    code.push(0x00);
    let subject = paralens_findings::Subject {
        chain_id: 1,
        address: alloy_primitives::Address::repeat_byte(0x11),
    };
    let finding = paralens_classify::rules::classify(subject, &code, 5).unwrap();
    let summary = explain::summarize(&[finding], None, Some(5));
    assert!(summary.starts_with("ERC-20 token"), "{summary}");
    assert!(
        summary.contains("Its code can mint new supply, can be paused (entry points in the code; who may call them is not checked)."),
        "{summary}"
    );
}
