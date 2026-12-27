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
    assert_eq!(b["result"]["supportedVersions"][0], mcp::PROTOCOL_VERSION);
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
    assert_eq!(
        names,
        [
            "explain_contract",
            "analyze_transaction",
            "check_recipient",
            "get_feed"
        ]
    );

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
        .insert("MCP-Protocol-Version", "2024-01-01".parse().unwrap());
    let (s, _, b) = send(&app, req).await;
    assert_eq!(
        (s, b["error"]["code"].as_i64()),
        (StatusCode::BAD_REQUEST, Some(-32022))
    );
    assert_eq!(b["error"]["data"]["supported"][0], mcp::PROTOCOL_VERSION);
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
    let cfg = X402Config::base_mainnet(Address::repeat_byte(0x11), "https://api.example");
    s.x402 = Some(cfg);
    let f = Arc::new(f);
    s.facilitator = Some(f.clone());
    (Arc::new(s), f)
}

fn contract_req(st: &AppState) -> x402::Requirements {
    st.x402
        .as_ref()
        .unwrap()
        .accepts_for(&pricing::EXPLAIN_CONTRACT, 1)
        .remove(0)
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

    let req = contract_req(&st);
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
    let mut payload = x402::good_payload(&contract_req(&st));
    payload["accepted"]["amount"] = json!("1");
    let (s, _, b) = send(&app, paid_request(TOKEN, &payload)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert!(b["error"].as_str().unwrap().contains("amount"));
    assert_eq!(fac.verifies.load(Ordering::SeqCst), 0);

    // A failed response (bad address) is not settled.
    let good = x402::good_payload(&contract_req(&st));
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

struct FakeTx {
    calls: AtomicUsize,
    registry: bool,
}

#[async_trait]
impl TxAnalyzer for FakeTx {
    async fn analyze(&self, hash: alloy_primitives::B256) -> Result<Value, TxError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if hash == alloy_primitives::B256::ZERO {
            return Err(TxError::NotFound);
        }
        Ok(json!({
            "tx": {"hash": format!("{hash}"), "block_number": 21_000_000},
            "classification": {"intent_kind": "Swap", "confidence": "High"},
        }))
    }
    fn engine(&self) -> String {
        "fake 0".into()
    }
    fn protocol_registry(&self) -> bool {
        self.registry
    }
}

const TX: &str =
    "/v1/transactions/1/0x1111111111111111111111111111111111111111111111111111111111111111";

fn tx_state(dir: &std::path::Path) -> AppState {
    let mut s = state(dir);
    s.tx.insert(
        1,
        Arc::new(FakeTx {
            calls: AtomicUsize::new(0),
            registry: true,
        }),
    );
    s.tx.insert(
        8453,
        Arc::new(FakeTx {
            calls: AtomicUsize::new(0),
            registry: false,
        }),
    );
    s
}

#[tokio::test]
async fn transactions_are_analyzed_with_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let app = router(Arc::new(tx_state(dir.path())));
    let (s, h, b) = send(&app, get(TX)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(h.get("x-request-id").is_some());
    assert_eq!(b["chain_id"], 1);
    assert_eq!(b["block_number"], 21_000_000);
    assert_eq!(b["report"]["classification"]["intent_kind"], "Swap");
    assert_eq!(b["meta"]["engine"], "fake 0");
    assert!(b["meta"]["basis"]["heuristic"].is_string());
    assert!(b["meta"]["analyzed_at"].as_str().unwrap().ends_with('Z'));

    // Base has no protocol registry: the limitation is stated.
    let (_, _, b) = send(
        &app,
        get("/v1/transactions/8453/0x1111111111111111111111111111111111111111111111111111111111111111"),
    )
    .await;
    assert!(b["meta"]["limitations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap().contains("Named protocol attribution")));

    for (path, status, code) in [
        ("/v1/transactions/1/0x12", StatusCode::BAD_REQUEST, "invalid_tx_hash"),
        (
            "/v1/transactions/10/0x1111111111111111111111111111111111111111111111111111111111111111",
            StatusCode::NOT_FOUND,
            "unsupported_chain",
        ),
        (
            "/v1/transactions/1/0x0000000000000000000000000000000000000000000000000000000000000000",
            StatusCode::NOT_FOUND,
            "tx_not_found",
        ),
        ("/v2/nothing", StatusCode::NOT_FOUND, "not_found"),
    ] {
        let (s, _, b) = send(&app, get(path)).await;
        assert_eq!((s, b["error"]["code"].as_str()), (status, Some(code)), "{path}");
    }
}

#[tokio::test]
async fn transaction_analysis_costs_its_own_price_and_failures_are_free() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = tx_state(dir.path());
    s.x402 = Some(X402Config::base_mainnet(
        Address::repeat_byte(0x11),
        "https://api.example",
    ));
    let fac = Arc::new(FakeFacilitator {
        valid: true,
        settle_ok: true,
        ..Default::default()
    });
    s.facilitator = Some(fac.clone());
    let st = Arc::new(s);
    let app = router(st.clone());

    let (s, _, b) = send(&app, get(TX)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(b["accepts"][0]["amount"], "20000");
    assert_eq!(b["accepts"][0]["maxTimeoutSeconds"], 180);

    // The contract price does not buy a transaction analysis.
    let cheap = x402::good_payload(&contract_req(&st));
    let (s, _, b) = send(&app, paid_request(TX, &cheap)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert!(b["error"].as_str().unwrap().contains("amount"), "{b}");

    let req = st
        .x402
        .as_ref()
        .unwrap()
        .accepts_for(&pricing::ANALYZE_TRANSACTION, 1)
        .remove(0);
    let missing =
        "/v1/transactions/1/0x0000000000000000000000000000000000000000000000000000000000000000";
    let (s, _, _) = send(&app, paid_request(missing, &x402::good_payload(&req))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        fac.settles.load(Ordering::SeqCst),
        0,
        "a 404 is not charged"
    );

    // The authorization freed by the failure buys the real analysis.
    let (s, h, _) = send(&app, paid_request(TX, &x402::good_payload(&req))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h.get("PAYMENT-RESPONSE").is_some());
    assert_eq!(fac.settles.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_settled_payment_cannot_be_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    s.x402 = Some(X402Config::base_mainnet(
        Address::repeat_byte(0x11),
        "https://api.example",
    ));
    s.payments = Payments::open(dir.path().join("payments/ledger.jsonl")).unwrap();
    let fac = Arc::new(FakeFacilitator {
        valid: true,
        settle_ok: true,
        ..Default::default()
    });
    s.facilitator = Some(fac.clone());
    let st = Arc::new(s);
    let app = router(st.clone());
    let p = x402::good_payload(&contract_req(&st));
    let (s, _, _) = send(&app, paid_request(TOKEN, &p)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = send(&app, paid_request(TOKEN, &p)).await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::PAYMENT_REQUIRED, Some("payment_already_used"))
    );
    assert_eq!(
        fac.verifies.load(Ordering::SeqCst),
        1,
        "a replay never reaches the facilitator"
    );

    let ledger = std::fs::read_to_string(dir.path().join("payments/ledger.jsonl")).unwrap();
    let outcomes: Vec<String> = ledger
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["outcome"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(outcomes, ["settled", "replay_rejected"]);
    assert_eq!(
        st.metrics.get(
            "paralens_x402_revenue_atomic_total",
            &[("product", "explain_contract"), ("network", "eip155:8453")]
        ),
        Some(10_000.0)
    );
}

#[tokio::test]
async fn batches_are_priced_per_address() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    s.x402 = Some(X402Config::base_mainnet(
        Address::repeat_byte(0x11),
        "https://api.example",
    ));
    let fac = Arc::new(FakeFacilitator {
        valid: true,
        settle_ok: true,
        ..Default::default()
    });
    s.facilitator = Some(fac.clone());
    let st = Arc::new(s);
    let app = router(st.clone());
    let a = "0x7070707070707070707070707070707070707070";
    let body = json!({"chain_id": 1, "addresses": [a, a, a]}).to_string();
    let post = |extra: Option<String>| {
        let mut b =
            HttpRequest::post("/v1/contracts/batch").header("content-type", "application/json");
        if let Some(h) = extra {
            b = b.header("PAYMENT-SIGNATURE", h);
        }
        b.body(Body::from(body.clone())).unwrap()
    };
    let (s, _, b) = send(&app, post(None)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(b["accepts"][0]["amount"], "24000");

    let req = st
        .x402
        .as_ref()
        .unwrap()
        .accepts_for(&pricing::EXPLAIN_CONTRACTS_BATCH, 3)
        .remove(0);
    let header =
        base64::engine::general_purpose::STANDARD.encode(x402::good_payload(&req).to_string());
    let (s, _, b) = send(&app, post(Some(header))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["explained"], 3);

    let bad = HttpRequest::post("/v1/contracts/batch")
        .body(Body::from(r#"{"chain_id":1,"addresses":["0x1"]}"#))
        .unwrap();
    let (s, _, b) = send(&app, bad).await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_request"))
    );
}

#[tokio::test]
async fn discovery_matches_what_is_charged() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = tx_state(dir.path());
    s.x402 = Some(X402Config::base_mainnet(
        Address::repeat_byte(0x11),
        "https://api.example",
    ));
    s.facilitator = Some(Arc::new(FakeFacilitator::default()));
    let app = router(Arc::new(s));

    let (s, _, root) = send(&app, get("/")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(root["links"]["openapi"], "https://api.example/openapi.json");
    assert_eq!(root["payments"]["networks"][0]["network"], "eip155:8453");

    let (_, _, pricing_doc) = send(&app, get("/v1/pricing")).await;
    let (_, _, required) = send(&app, get(TX)).await;
    let row = pricing_doc["operations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["operation"] == "analyze_transaction")
        .unwrap()
        .clone();
    assert_eq!(row["unit_price_atomic"], required["accepts"][0]["amount"]);

    let (_, _, caps) = send(&app, get("/v1/capabilities")).await;
    let chains = caps["chains"].as_array().unwrap();
    let base = chains.iter().find(|c| c["chain_id"] == 8453).unwrap();
    assert_eq!(
        base["operations"]["analyze_transaction"]["status"],
        "partial"
    );
    let arb = chains.iter().find(|c| c["chain_id"] == 42161).unwrap();
    assert_eq!(arb["supported"], false);

    let (s, _, wk) = send(&app, get("/.well-known/x402")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        wk["resources"].as_array().unwrap().len(),
        pricing::PRODUCTS.len()
    );

    let resp = app.clone().oneshot(get("/AGENTS.md")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/markdown"));

    let (s, _, oa) = send(&app, get("/openapi.json")).await;
    assert_eq!((s, oa["openapi"].as_str()), (StatusCode::OK, Some("3.1.0")));
}

#[tokio::test]
async fn mcp_tools_take_x402_in_meta() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = tx_state(dir.path());
    s.x402 = Some(X402Config::base_mainnet(
        Address::repeat_byte(0x11),
        "https://api.example",
    ));
    let fac = Arc::new(FakeFacilitator {
        valid: true,
        settle_ok: true,
        ..Default::default()
    });
    s.facilitator = Some(fac.clone());
    let st = Arc::new(s);
    let app = router(st.clone());
    let hash = "0x1111111111111111111111111111111111111111111111111111111111111111";

    let call = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"_meta":meta(),"name":"analyze_transaction","arguments":{"chain_id":1,"tx_hash":hash}}});
    let (_, _, b) = send(&app, mcp(&call, "tools/call", Some("analyze_transaction"))).await;
    assert_eq!(b["result"]["isError"], true);
    let required = &b["result"]["structuredContent"];
    assert_eq!(required["x402Version"], 2);
    assert_eq!(required["accepts"][0]["amount"], "20000");
    assert_eq!(
        required["extensions"]["bazaar"]["info"]["input"]["type"],
        "mcp"
    );

    let req: x402::Requirements = serde_json::from_value(required["accepts"][0].clone()).unwrap();
    let mut m = meta();
    m["x402/payment"] = x402::good_payload(&req);
    let call = json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"_meta":m,"name":"analyze_transaction","arguments":{"chain_id":1,"tx_hash":hash}}});
    let (_, _, b) = send(&app, mcp(&call, "tools/call", Some("analyze_transaction"))).await;
    assert_eq!(b["result"]["isError"], false, "{b}");
    assert_eq!(
        b["result"]["structuredContent"]["report"]["classification"]["intent_kind"],
        "Swap"
    );
    assert_eq!(
        b["result"]["_meta"]["x402/payment-response"]["transaction"],
        "0xabc"
    );
    assert_eq!(fac.settles.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_limit_is_per_client_behind_a_local_proxy() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    s.rate_limit_per_minute = 1;
    s.trust_forwarded = true;
    let app = router(Arc::new(s));
    let from = |client: &str| {
        let mut r = HttpRequest::get("/v1/pricing")
            .header("x-forwarded-for", client)
            .body(Body::empty())
            .unwrap();
        r.extensions_mut().insert(axum::extract::ConnectInfo(
            "127.0.0.1:9999".parse::<std::net::SocketAddr>().unwrap(),
        ));
        r
    };
    assert_eq!(send(&app, from("203.0.113.1")).await.0, StatusCode::OK);
    assert_eq!(send(&app, from("203.0.113.2")).await.0, StatusCode::OK);
    assert_eq!(
        send(&app, from("203.0.113.1")).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn traffic_is_counted_by_client_family_without_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path());
    s.trust_forwarded = true;
    let s = Arc::new(s);
    let app = router(s.clone());
    let from = |client: &str, ua: &str| {
        let mut r = HttpRequest::get("/v1/pricing")
            .header("x-forwarded-for", client)
            .header("user-agent", ua)
            .body(Body::empty())
            .unwrap();
        r.extensions_mut().insert(axum::extract::ConnectInfo(
            "127.0.0.1:9999".parse::<std::net::SocketAddr>().unwrap(),
        ));
        r
    };
    send(&app, from("203.0.113.1", "Claude-User/1.0")).await;
    send(&app, from("203.0.113.1", "Claude-User/1.0")).await;
    send(&app, from("203.0.113.2", "curl/8.7.1")).await;
    let m = &s.metrics;
    let labels = |c| [("client", c), ("route", "/v1/pricing"), ("class", "2xx")];
    assert_eq!(
        m.get("paralens_client_requests_total", &labels("claude")),
        Some(2.0)
    );
    assert_eq!(
        m.get("paralens_client_requests_total", &labels("curl")),
        Some(1.0)
    );
    assert_eq!(m.get("paralens_unique_clients_today", &[]), Some(2.0));
    assert_eq!(
        m.get(
            "paralens_http_request_duration_seconds_count",
            &[("route", "/v1/pricing")]
        ),
        Some(3.0)
    );
    let text = m.render();
    assert!(!text.contains("203.0.113"), "addresses never reach metrics");
}

/// A client that speaks an `initialize`-based version, as most still do.
#[tokio::test]
async fn mcp_serves_clients_from_before_2026_07() {
    let dir = tempfile::tempdir().unwrap();
    crate::recipients::tests::publish(dir.path(), 30);
    let mut s = tx_state(dir.path());
    s.twins_dir = Some(dir.path().to_path_buf());
    s.x402 = Some(X402Config::base_mainnet(
        Address::repeat_byte(0x11),
        "https://api.example",
    ));
    s.facilitator = Some(Arc::new(FakeFacilitator::default()));
    let app = router(Arc::new(s));
    let post = |body: Value, version: Option<&str>| {
        let mut b = HttpRequest::post("/mcp").header("content-type", "application/json");
        if let Some(v) = version {
            b = b.header("MCP-Protocol-Version", v);
        }
        b.body(Body::from(body.to_string())).unwrap()
    };
    for asked in mcp::LEGACY_VERSIONS {
        let init = json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":asked,"capabilities":{},"clientInfo":{"name":"t","version":"1"}}});
        let (st, _, b) = send(&app, post(init, None)).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(b["result"]["protocolVersion"], asked);
        assert!(b["result"]["capabilities"]["tools"].is_object());
    }
    // An unknown version is answered with one we do speak.
    let init = json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2024-11-05"}});
    let (_, _, b) = send(&app, post(init, None)).await;
    assert_eq!(b["result"]["protocolVersion"], mcp::LEGACY_VERSIONS[0]);

    let v = Some("2025-06-18");
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let (st, _, _) = send(&app, post(ready, v)).await;
    assert_eq!(st, StatusCode::ACCEPTED);
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let (_, _, b) = send(&app, post(list, v)).await;
    assert_eq!(b["result"]["tools"].as_array().unwrap().len(), 4);

    // The free tool answers without a payment; a paid one says what it costs.
    use crate::recipients::tests::{TWIN, WALLET};
    let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"check_recipient","arguments":{"chain_id":1,"wallet":WALLET,"recipient":TWIN}}});
    let (_, _, b) = send(&app, post(call, v)).await;
    assert_eq!(b["result"]["structuredContent"]["verdict"], "planted_twin");
    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"explain_contract","arguments":{"chain_id":1,"address":TWIN}}});
    let (_, _, b) = send(&app, post(call, v)).await;
    assert_eq!(b["result"]["isError"], true);
    assert_eq!(b["result"]["structuredContent"]["x402Version"], 2);
    assert!(b["result"]["content"][1]["text"]
        .as_str()
        .unwrap()
        .contains("$0.01"));

    // An unknown method must not look like an expired session (HTTP 404).
    let (st, _, b) = send(
        &app,
        post(json!({"jsonrpc":"2.0","id":4,"method":"resources/list"}), v),
    )
    .await;
    assert_eq!(
        (st, b["error"]["code"].as_i64()),
        (StatusCode::OK, Some(-32601))
    );
}

#[tokio::test]
async fn web_pages_can_call_the_api_but_not_mcp_or_metrics() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = paid_state(dir.path(), FakeFacilitator::default());
    let app = router(st);
    let preflight = |path: &str| {
        HttpRequest::options(path)
            .header("origin", "https://somewhere.example")
            .header("access-control-request-method", "GET")
            .header("access-control-request-headers", "payment-signature")
            .body(Body::empty())
            .unwrap()
    };
    let (s, h, _) = send(&app, preflight(TOKEN)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(h["access-control-allow-origin"], "*");
    assert!(h["access-control-allow-headers"]
        .to_str()
        .unwrap()
        .contains("PAYMENT-SIGNATURE"));
    // The 402 itself must be readable, with its payment terms.
    let (s, h, _) = send(&app, get(TOKEN)).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(h["access-control-allow-origin"], "*");
    assert!(h["access-control-expose-headers"]
        .to_str()
        .unwrap()
        .contains("PAYMENT-REQUIRED"));
    for closed in ["/mcp", "/metrics"] {
        let (_, h, _) = send(&app, preflight(closed)).await;
        assert!(h.get("access-control-allow-origin").is_none(), "{closed}");
    }
}
