//! x402 v2, `exact` scheme (EIP-3009 USDC), `docs/architecture/delivery.md`.
//!
//! Flow: no `PAYMENT-SIGNATURE` → 402 with `PAYMENT-REQUIRED`. With one:
//! local checks, a replay claim on `(network, from, nonce)`, facilitator
//! `/verify`, the handler, then `/settle`. A failed handler is not charged; a
//! failed settle withholds the body. Every outcome is appended to the payment
//! ledger (`payments/ledger.jsonl` under the data root).
//!
//! The price comes from [`crate::pricing`], per route and per unit, so what
//! `/v1/pricing` advertises is what this middleware asks for.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use alloy_primitives::Address;
use async_trait::async_trait;
use axum::body::Body;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::pricing::{self, Product};
use crate::{AppState, RequestId};

pub const VERSION: u64 = 2;
pub const BASE_MAINNET: &str = "eip155:8453";
pub const BASE_SEPOLIA: &str = "eip155:84532";
/// Base USDC; EIP-712 domain read on chain: name `USD Coin`, version `2`.
pub const BASE_USDC: Address =
    alloy_primitives::address!("833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
/// Base Sepolia USDC. Its EIP-712 domain is not assumed: `paralens x402
/// check` reads it on chain before the server will start on testnet.
pub const BASE_SEPOLIA_USDC: Address =
    alloy_primitives::address!("036CbD53842c5426634e7929541eC2318f3dCF7e");
/// The service name in `resource.serviceName` (at most 32 ASCII characters).
pub const SERVICE_NAME: &str = "ParaLens";
/// Largest batch request body the middleware buffers to price it.
const MAX_PRICED_BODY: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Requirements {
    pub scheme: String,
    pub network: String,
    pub amount: String,
    pub asset: String,
    pub pay_to: String,
    pub max_timeout_seconds: u64,
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    pub name: String,
    pub version: String,
}

/// One network and asset a payer may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentOption {
    /// CAIP-2, e.g. `eip155:8453`.
    pub network: String,
    pub asset: Address,
    /// EIP-712 domain of the asset, read on chain.
    pub domain_name: String,
    pub domain_version: String,
}

impl PaymentOption {
    /// Base mainnet USDC with the verified domain.
    #[must_use]
    pub fn base_mainnet() -> Self {
        Self {
            network: BASE_MAINNET.into(),
            asset: BASE_USDC,
            domain_name: "USD Coin".into(),
            domain_version: "2".into(),
        }
    }

    /// Base Sepolia USDC; the domain must come from an on-chain read.
    #[must_use]
    pub fn base_sepolia(domain_name: &str, domain_version: &str) -> Self {
        Self {
            network: BASE_SEPOLIA.into(),
            asset: BASE_SEPOLIA_USDC,
            domain_name: domain_name.into(),
            domain_version: domain_version.into(),
        }
    }

    /// Whether this is a test network (no real value moves).
    #[must_use]
    pub fn is_testnet(&self) -> bool {
        self.network == BASE_SEPOLIA
    }
}

#[derive(Debug, Clone)]
pub struct X402Config {
    /// Accepted networks, in the order they are offered.
    pub options: Vec<PaymentOption>,
    pub pay_to: Address,
    /// Public origin used in `resource.url`, e.g. `https://api.paralens.ai`.
    pub public_url: String,
}

impl X402Config {
    #[must_use]
    pub fn new(options: Vec<PaymentOption>, pay_to: Address, public_url: &str) -> Self {
        Self {
            options,
            pay_to,
            public_url: public_url.trim_end_matches('/').into(),
        }
    }

    /// Base mainnet USDC only.
    #[must_use]
    pub fn base_mainnet(pay_to: Address, public_url: &str) -> Self {
        Self::new(vec![PaymentOption::base_mainnet()], pay_to, public_url)
    }

    /// One `accepts` entry per option, for `amount` atomic units.
    #[must_use]
    pub fn accepts(&self, amount: u64, max_timeout_seconds: u64) -> Vec<Requirements> {
        self.options
            .iter()
            .map(|o| Requirements {
                scheme: "exact".into(),
                network: o.network.clone(),
                amount: amount.to_string(),
                asset: o.asset.to_checksum(None),
                pay_to: self.pay_to.to_checksum(None),
                max_timeout_seconds,
                extra: Extra {
                    name: o.domain_name.clone(),
                    version: o.domain_version.clone(),
                },
            })
            .collect()
    }

    /// The `accepts` for one unit of a product.
    #[must_use]
    pub fn accepts_for(&self, product: &Product, units: u32) -> Vec<Requirements> {
        self.accepts(
            product.unit_price_atomic * u64::from(units),
            product.max_timeout_seconds,
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyResponse {
    pub is_valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettleResponse {
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer: Option<String>,
    #[serde(default)]
    pub transaction: String,
    #[serde(default)]
    pub network: String,
}

/// A facilitator: `/verify` and `/settle`.
#[async_trait]
pub trait Facilitator: Send + Sync {
    /// # Errors
    /// Transport or protocol failure, without URLs.
    async fn verify(
        &self,
        payload: &Value,
        requirements: &Requirements,
    ) -> Result<VerifyResponse, String>;
    /// # Errors
    /// Transport or protocol failure, without URLs.
    async fn settle(
        &self,
        payload: &Value,
        requirements: &Requirements,
    ) -> Result<SettleResponse, String>;
}

/// How requests to the facilitator authenticate.
pub enum FacilitatorAuth {
    /// No `Authorization` header (the public x402.org testnet facilitator).
    None,
    /// A fixed `Authorization` header value.
    Static(String),
    /// Coinbase CDP: a fresh EdDSA-signed JWT per request, bound to its
    /// method and path, valid for two minutes.
    Cdp(CdpKey),
    /// PayAI: a fresh EdDSA-signed JWT per request (`iss` `payai-merchant`).
    PayAi(PayAiKey),
}

/// A CDP Ed25519 API key.
pub struct CdpKey {
    id: String,
    pair: ring::signature::Ed25519KeyPair,
}

impl CdpKey {
    /// From the key id and its secret as CDP issues it: base64 of 64 bytes,
    /// the 32-byte seed followed by the public key.
    ///
    /// # Errors
    /// The secret is not a base64 Ed25519 key (CDP's legacy ECDSA PEM keys are
    /// not supported: create an Ed25519 key instead), or its public half does
    /// not match the seed.
    pub fn new(id: &str, secret: &str) -> Result<Self, String> {
        use base64::Engine as _;
        if secret.contains("BEGIN EC PRIVATE KEY") {
            return Err("CDP ECDSA keys are not supported; create an Ed25519 API key".into());
        }
        let raw = base64::engine::general_purpose::STANDARD
            .decode(secret.trim())
            .map_err(|_| "CDP API key secret is not base64".to_string())?;
        if raw.len() != 64 {
            return Err("CDP API key secret is not a 64-byte Ed25519 key".into());
        }
        let pair =
            ring::signature::Ed25519KeyPair::from_seed_and_public_key(&raw[..32], &raw[32..])
                .map_err(|_| {
                    "CDP API key secret: public key does not match the seed".to_string()
                })?;
        if id.trim().is_empty() {
            return Err("CDP API key id is empty".into());
        }
        Ok(Self {
            id: id.trim().to_string(),
            pair,
        })
    }

    /// A JWT for one request. `uri` is `"METHOD host/path"`, without scheme.
    fn jwt(&self, uri: &str, now: u64, nonce: &str) -> String {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let header = json!({"alg": "EdDSA", "kid": self.id, "typ": "JWT", "nonce": nonce});
        let claims = json!({
            "sub": self.id,
            "iss": "cdp",
            "aud": ["cdp_service"],
            "nbf": now,
            "exp": now + 120,
            "uri": uri,
        });
        let signing_input = format!(
            "{}.{}",
            b64.encode(header.to_string()),
            b64.encode(claims.to_string())
        );
        let sig = self.pair.sign(signing_input.as_bytes());
        format!("{signing_input}.{}", b64.encode(sig.as_ref()))
    }
}

/// A PayAI API key: the id, and the Ed25519 private key as base64 PKCS#8 DER
/// (an optional `payai_sk_` prefix is removed).
pub struct PayAiKey {
    id: String,
    pair: ring::signature::Ed25519KeyPair,
}

impl PayAiKey {
    /// # Errors
    /// The id is empty, or the secret is not a base64 Ed25519 PKCS#8 key.
    pub fn new(id: &str, secret: &str) -> Result<Self, String> {
        use base64::Engine as _;
        let id = id.trim();
        if id.is_empty() {
            return Err("PayAI API key id is empty".into());
        }
        let secret = secret.trim();
        let secret = secret.strip_prefix("payai_sk_").unwrap_or(secret);
        let der = base64::engine::general_purpose::STANDARD
            .decode(secret)
            .map_err(|_| "PayAI API key secret is not base64".to_string())?;
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der)
            .map_err(|_| "PayAI API key secret is not an Ed25519 PKCS#8 key".to_string())?;
        Ok(Self {
            id: id.to_string(),
            pair,
        })
    }

    /// A token valid for two minutes, as PayAI's authentication page specifies.
    fn jwt(&self, now: u64, jti: &str) -> String {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let header = json!({"alg": "EdDSA", "typ": "JWT", "kid": self.id});
        let payload = json!({
            "sub": self.id,
            "iss": "payai-merchant",
            "iat": now,
            "exp": now + 120,
            "jti": jti,
        });
        let signing_input = format!(
            "{}.{}",
            b64.encode(header.to_string()),
            b64.encode(payload.to_string())
        );
        let sig = self.pair.sign(signing_input.as_bytes());
        format!("{signing_input}.{}", b64.encode(sig.as_ref()))
    }
}

/// A random RFC 4122 version-4 UUID.
fn uuid_v4() -> Result<String, String> {
    let mut b = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b)
        .map_err(|_| "no randomness for the JWT id".to_string())?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex_lower(&b);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    ))
}

impl FacilitatorAuth {
    fn header(&self, method: &str, url: &str) -> Result<Option<String>, String> {
        match self {
            Self::None => Ok(None),
            Self::Static(v) => Ok(Some(v.clone())),
            Self::PayAi(key) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "system clock before 1970".to_string())?
                    .as_secs();
                Ok(Some(format!("Bearer {}", key.jwt(now, &uuid_v4()?))))
            }
            Self::Cdp(key) => {
                let host_path = url
                    .split_once("://")
                    .map_or(url, |(_, rest)| rest)
                    .split(['?', '#'])
                    .next()
                    .unwrap_or_default();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "system clock before 1970".to_string())?
                    .as_secs();
                let mut nonce = [0u8; 16];
                ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce)
                    .map_err(|_| "no randomness for the JWT nonce".to_string())?;
                let jwt = key.jwt(&format!("{method} {host_path}"), now, &hex_lower(&nonce));
                Ok(Some(format!("Bearer {jwt}")))
            }
        }
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// A facilitator over HTTP.
pub struct HttpFacilitator {
    http: reqwest::Client,
    base: String,
    auth: FacilitatorAuth,
}

impl HttpFacilitator {
    #[must_use]
    pub fn new(base: &str, auth: FacilitatorAuth) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .expect("static client configuration"),
            base: base.trim_end_matches('/').to_string(),
            auth,
        }
    }

    async fn post<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        payload: &Value,
        req: &Requirements,
    ) -> Result<T, String> {
        let body =
            json!({"x402Version": VERSION, "paymentPayload": payload, "paymentRequirements": req});
        let url = format!("{}/{path}", self.base);
        let mut r = self.http.post(&url).json(&body);
        if let Some(a) = self.auth.header("POST", &url)? {
            r = r.header("Authorization", a);
        }
        let resp = r.send().await.map_err(|e| e.without_url().to_string())?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| e.without_url().to_string())?;
        serde_json::from_str(&text)
            .map_err(|_| format!("facilitator {path}: HTTP {status}: unexpected body"))
    }

    /// `GET /supported`.
    ///
    /// # Errors
    /// Transport or parse failure, or a non-success status.
    pub async fn supported(&self) -> Result<Value, String> {
        let url = format!("{}/supported", self.base);
        let mut r = self.http.get(&url);
        if let Some(a) = self.auth.header("GET", &url)? {
            r = r.header("Authorization", a);
        }
        let resp = r.send().await.map_err(|e| e.without_url().to_string())?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("facilitator supported: HTTP {status}"));
        }
        resp.json().await.map_err(|e| e.without_url().to_string())
    }
}

#[async_trait]
impl Facilitator for HttpFacilitator {
    async fn verify(
        &self,
        payload: &Value,
        requirements: &Requirements,
    ) -> Result<VerifyResponse, String> {
        self.post("verify", payload, requirements).await
    }
    async fn settle(
        &self,
        payload: &Value,
        requirements: &Requirements,
    ) -> Result<SettleResponse, String> {
        self.post("settle", payload, requirements).await
    }
}

pub(crate) fn b64(v: &impl Serialize) -> HeaderValue {
    let text = serde_json::to_vec(v).unwrap_or_default();
    HeaderValue::from_str(&base64::engine::general_purpose::STANDARD.encode(text))
        .expect("base64 is a valid header value")
}

fn same_address(a: Option<&str>, b: &str) -> bool {
    a.is_some_and(|a| a.eq_ignore_ascii_case(b))
}

/// The checks made before calling the facilitator.
///
/// # Errors
/// Returns the reason the payload does not match what this server issues.
pub fn check_payload(payload: &Value, req: &Requirements) -> Result<(), String> {
    if payload.get("x402Version").and_then(Value::as_u64) != Some(VERSION) {
        return Err("invalid_x402_version: x402Version must be 2".into());
    }
    let accepted = payload.get("accepted").ok_or("missing accepted")?;
    let s = |k: &str| accepted.get(k).and_then(Value::as_str);
    if s("scheme") != Some(req.scheme.as_str()) || s("network") != Some(req.network.as_str()) {
        return Err("accepted scheme or network does not match".into());
    }
    if !same_address(s("asset"), &req.asset) || !same_address(s("payTo"), &req.pay_to) {
        return Err("accepted asset or payTo does not match".into());
    }
    if s("amount") != Some(req.amount.as_str()) {
        return Err("accepted amount does not match the price of this request".into());
    }
    let auth = payload
        .get("payload")
        .and_then(|p| p.get("authorization"))
        .ok_or("missing payload.authorization")?;
    if !same_address(auth.get("to").and_then(Value::as_str), &req.pay_to) {
        return Err("authorization.to is not payTo".into());
    }
    if auth.get("value").and_then(Value::as_str) != Some(req.amount.as_str()) {
        return Err("authorization.value is not the amount".into());
    }
    Ok(())
}

/// The `accepts` entry the payload chose, checked.
///
/// # Errors
/// No entry for the payload's network, or the payload does not match it.
pub fn select<'a>(
    payload: &Value,
    accepts: &'a [Requirements],
) -> Result<&'a Requirements, String> {
    let network = payload
        .get("accepted")
        .and_then(|a| a.get("network"))
        .and_then(Value::as_str)
        .ok_or("missing accepted.network")?;
    let req = accepts
        .iter()
        .find(|r| r.network == network)
        .ok_or_else(|| format!("invalid_network: {network} is not accepted"))?;
    check_payload(payload, req)?;
    Ok(req)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `(network, from, nonce)`, lowercased, and the authorization's expiry.
fn payment_key(payload: &Value, network: &str) -> Option<(String, u64)> {
    let auth = payload.get("payload")?.get("authorization")?;
    let from = auth.get("from")?.as_str()?.to_ascii_lowercase();
    let nonce = auth.get("nonce")?.as_str()?.to_ascii_lowercase();
    let valid_before = auth
        .get("validBefore")
        .and_then(|v| {
            v.as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v.as_u64())
        })
        .unwrap_or(u64::MAX);
    Some((format!("{network}|{from}|{nonce}"), valid_before))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Claim {
    InFlight,
    Used,
}

/// One line of the payment ledger.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// Unix seconds.
    pub ts: u64,
    pub request_id: String,
    pub product: String,
    pub resource: String,
    pub network: String,
    pub amount_atomic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub transaction: String,
    /// `settled`, `settle_failed`, `verify_rejected`, `not_charged`, `replay_rejected`.
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The replay key, so a restart keeps refusing a used authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_before: Option<u64>,
}

/// Replay protection and the payment ledger.
pub struct Payments {
    seen: Mutex<HashMap<String, (Claim, u64)>>,
    ledger: Option<PathBuf>,
}

impl Default for Payments {
    fn default() -> Self {
        Self {
            seen: Mutex::new(HashMap::new()),
            ledger: None,
        }
    }
}

impl Payments {
    /// Open (or create) the ledger and reload the authorizations it settled
    /// that have not expired.
    ///
    /// # Errors
    /// The ledger directory cannot be created.
    pub fn open(ledger: PathBuf) -> std::io::Result<Self> {
        if let Some(dir) = ledger.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut seen = HashMap::new();
        let now = now_secs();
        if let Ok(text) = std::fs::read_to_string(&ledger) {
            for line in text.lines() {
                let Ok(e) = serde_json::from_str::<LedgerEntry>(line) else {
                    continue;
                };
                if let (Some(id), Some(vb)) = (e.payment_id, e.valid_before) {
                    if vb > now && (e.outcome == "settled" || !e.transaction.is_empty()) {
                        seen.insert(id, (Claim::Used, vb));
                    }
                }
            }
        }
        Ok(Self {
            seen: Mutex::new(seen),
            ledger: Some(ledger),
        })
    }

    fn claim(&self, key: &str, valid_before: u64) -> Result<(), &'static str> {
        let mut seen = self.seen.lock().expect("payments lock");
        if seen.len() > 50_000 {
            let now = now_secs();
            seen.retain(|_, (c, vb)| *c == Claim::InFlight || *vb > now);
        }
        match seen.get(key) {
            Some((Claim::InFlight, _)) => Err("payment_in_progress"),
            Some((Claim::Used, _)) => Err("payment_already_used"),
            None => {
                seen.insert(key.to_string(), (Claim::InFlight, valid_before));
                Ok(())
            }
        }
    }

    fn release(&self, key: &str) {
        self.seen.lock().expect("payments lock").remove(key);
    }

    fn mark_used(&self, key: &str) {
        if let Some(e) = self.seen.lock().expect("payments lock").get_mut(key) {
            e.0 = Claim::Used;
        }
    }

    fn record(&self, entry: &LedgerEntry) {
        let Some(path) = &self.ledger else {
            return;
        };
        let line = match serde_json::to_string(entry) {
            Ok(l) => l,
            Err(_) => return,
        };
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = written {
            tracing::error!(error = %e, "payment ledger write failed");
        }
    }
}

/// What the resource server tells a client: the body of a 402.
#[must_use]
pub fn payment_required_body(
    cfg: &X402Config,
    product: &Product,
    resource_path: &str,
    units: u32,
    error: Option<&str>,
) -> Value {
    let mut body = json!({
        "x402Version": VERSION,
        "resource": {
            "url": format!("{}{resource_path}", cfg.public_url),
            "description": product.description,
            "mimeType": "application/json",
            "serviceName": SERVICE_NAME,
            "tags": ["onchain", "ethereum", "base", "evm", "agents"],
        },
        "accepts": cfg.accepts_for(product, units),
        "extensions": {"bazaar": bazaar(product)},
    });
    if let Some(e) = error {
        body["error"] = Value::String(e.to_string());
    }
    body
}

/// Bazaar discovery metadata (`extensions.bazaar`): how to call the resource
/// and what comes back, plus a JSON Schema for that description.
#[must_use]
pub fn bazaar(product: &Product) -> Value {
    let input = match product.id {
        "explain_contracts_batch" => json!({
            "type": "http",
            "method": "POST",
            "bodyType": "json",
            "body": {"chain_id": 8453, "addresses": ["0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913"]},
        }),
        _ => json!({"type": "http", "method": product.method.as_str()}),
    };
    let mut out = json!({
        "info": {
            "input": input,
            "output": {"type": "json", "schema": format!("/openapi.json#/paths/{}", product.route.replace('/', "~1"))},
        },
        "schema": {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": {
                "input": {
                    "type": "object",
                    "properties": {
                        "type": {"const": "http"},
                        "method": {"const": product.method.as_str()},
                    },
                    "required": ["type", "method"],
                },
                "output": {"type": "object"},
            },
            "required": ["input"],
        },
    });
    if product.route_template.contains(':') {
        out["routeTemplate"] = Value::String(product.route_template.to_string());
    }
    out
}

fn decode_payment(raw: &HeaderValue) -> Result<Value, String> {
    raw.to_str()
        .map_err(|e| e.to_string())
        .and_then(|s| {
            base64::engine::general_purpose::STANDARD
                .decode(s.trim())
                .map_err(|e| e.to_string())
        })
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
}

/// Why a payment was not accepted.
#[derive(Debug, Clone)]
pub enum PayError {
    /// The payload is wrong or the facilitator says it is invalid: 402 again.
    Rejected(String),
    /// The facilitator could not be reached: 502, nothing charged.
    Facilitator,
}

/// A verified payment, claimed against replay, not yet settled.
pub struct Verified {
    pub requirements: Requirements,
    pub payer: Option<String>,
    key: Option<String>,
    valid_before: Option<u64>,
}

/// Context recorded with every ledger line.
pub struct Charge<'a> {
    pub product: &'a Product,
    pub resource: &'a str,
    pub request_id: &'a str,
}

fn ledger_line(c: &Charge<'_>, req: Option<&Requirements>, outcome: &str) -> LedgerEntry {
    LedgerEntry {
        ts: now_secs(),
        request_id: c.request_id.to_string(),
        product: c.product.id.to_string(),
        resource: c.resource.to_string(),
        network: req.map(|r| r.network.clone()).unwrap_or_default(),
        amount_atomic: req.map(|r| r.amount.clone()).unwrap_or_default(),
        payer: None,
        transaction: String::new(),
        outcome: outcome.to_string(),
        reason: None,
        payment_id: None,
        valid_before: None,
    }
}

fn reject_metric(state: &AppState, product: &Product, reason: &str) {
    let class = reason.split(':').next().unwrap_or("invalid").trim();
    let class: String = class
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(48)
        .collect();
    state.metrics.inc(
        "paralens_x402_rejected_total",
        "Paid requests rejected before or at verify",
        &[("product", product.id), ("reason", &class)],
    );
}

/// Local checks, replay claim and facilitator `/verify`.
///
/// # Errors
/// [`PayError`] when the payment cannot be accepted.
pub async fn verify(
    state: &AppState,
    facilitator: &dyn Facilitator,
    payload: &Value,
    accepts: &[Requirements],
    charge: &Charge<'_>,
) -> Result<Verified, PayError> {
    let req = match select(payload, accepts) {
        Ok(r) => r.clone(),
        Err(e) => {
            reject_metric(state, charge.product, &e);
            return Err(PayError::Rejected(e));
        }
    };
    let key = payment_key(payload, &req.network);
    if let Some((k, vb)) = &key {
        if let Err(reason) = state.payments.claim(k, *vb) {
            reject_metric(state, charge.product, reason);
            let mut line = ledger_line(charge, Some(&req), "replay_rejected");
            line.reason = Some(reason.into());
            state.payments.record(&line);
            return Err(PayError::Rejected(reason.into()));
        }
    }
    let release = |state: &AppState| {
        if let Some((k, _)) = &key {
            state.payments.release(k);
        }
    };
    match facilitator.verify(payload, &req).await {
        Ok(v) if v.is_valid => Ok(Verified {
            requirements: req,
            payer: v.payer,
            valid_before: key.as_ref().map(|k| k.1),
            key: key.map(|k| k.0),
        }),
        Ok(v) => {
            release(state);
            let reason = v.invalid_reason.unwrap_or_else(|| "invalid_payload".into());
            reject_metric(state, charge.product, &reason);
            let mut line = ledger_line(charge, Some(&req), "verify_rejected");
            line.payer = v.payer;
            line.reason = Some(reason.clone());
            state.payments.record(&line);
            Err(PayError::Rejected(reason))
        }
        Err(e) => {
            release(state);
            tracing::warn!(error = %e, "x402 verify failed");
            state.metrics.inc(
                "paralens_x402_facilitator_errors_total",
                "Facilitator transport failures",
                &[("call", "verify")],
            );
            Err(PayError::Facilitator)
        }
    }
}

/// The handler failed: free the authorization so it can be used again.
pub fn not_charged(state: &AppState, v: &Verified, charge: &Charge<'_>, reason: &str) {
    if let Some(k) = &v.key {
        state.payments.release(k);
    }
    state.metrics.inc(
        "paralens_x402_not_charged_total",
        "Verified requests whose response failed, so nothing was settled",
        &[("product", charge.product.id)],
    );
    let mut line = ledger_line(charge, Some(&v.requirements), "not_charged");
    line.payer.clone_from(&v.payer);
    line.reason = Some(reason.to_string());
    state.payments.record(&line);
}

/// Facilitator `/settle`, retried once on `settlement_pending`.
///
/// # Errors
/// The settlement response (failed) or `None` when the facilitator was unreachable.
pub async fn settle(
    state: &AppState,
    facilitator: &dyn Facilitator,
    payload: &Value,
    v: &Verified,
    charge: &Charge<'_>,
) -> Result<SettleResponse, Option<SettleResponse>> {
    let req = &v.requirements;
    let mut settled = facilitator.settle(payload, req).await;
    if matches!(&settled, Ok(s) if !s.success && s.error_reason.as_deref() == Some("settlement_pending"))
    {
        tokio::time::sleep(Duration::from_secs(2)).await;
        settled = facilitator.settle(payload, req).await;
    }
    let mut line = ledger_line(charge, Some(req), "settled");
    line.payer.clone_from(&v.payer);
    line.payment_id.clone_from(&v.key);
    line.valid_before = v.valid_before;
    let outcome = match settled {
        Ok(s) if s.success => {
            if let Some(k) = &v.key {
                state.payments.mark_used(k);
            }
            let amount: f64 = req.amount.parse().unwrap_or(0.0);
            state.metrics.inc_by(
                "paralens_x402_revenue_atomic_total",
                "Settled revenue in asset atomic units (USDC: 1e-6)",
                &[("product", charge.product.id), ("network", &req.network)],
                amount,
            );
            line.transaction.clone_from(&s.transaction);
            if line.payer.is_none() {
                line.payer.clone_from(&s.payer);
            }
            Ok(s)
        }
        Ok(s) => {
            // A broadcast transaction may still land: keep the authorization used.
            match &v.key {
                Some(k) if !s.transaction.is_empty() => state.payments.mark_used(k),
                Some(k) => state.payments.release(k),
                None => {}
            }
            line.outcome = "settle_failed".into();
            line.reason.clone_from(&s.error_reason);
            line.transaction.clone_from(&s.transaction);
            Err(Some(s))
        }
        Err(e) => {
            // Unknown whether it was broadcast: keep it used until it expires.
            if let Some(k) = &v.key {
                state.payments.mark_used(k);
            }
            tracing::warn!(error = %e, "x402 settle failed");
            state.metrics.inc(
                "paralens_x402_facilitator_errors_total",
                "Facilitator transport failures",
                &[("call", "settle")],
            );
            line.outcome = "settle_failed".into();
            line.reason = Some("facilitator unreachable".into());
            Err(None)
        }
    };
    state.metrics.inc(
        "paralens_x402_settlements_total",
        "x402 settle outcomes",
        &[
            ("product", charge.product.id),
            ("network", &req.network),
            (
                "outcome",
                if outcome.is_ok() { "settled" } else { "failed" },
            ),
        ],
    );
    state.payments.record(&line);
    outcome
}

fn payment_required(
    cfg: &X402Config,
    product: &Product,
    path: &str,
    units: u32,
    error: Option<&str>,
) -> Response {
    let body = payment_required_body(cfg, product, path, units, error);
    let mut resp = (StatusCode::PAYMENT_REQUIRED, axum::Json(body.clone())).into_response();
    resp.headers_mut().insert("PAYMENT-REQUIRED", b64(&body));
    resp
}

/// How many units a batch body asks for. Invalid input is rejected before
/// any payment is asked for.
fn batch_units(body: &[u8], product: &Product) -> Result<u32, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "body must be JSON".to_string())?;
    let addresses = v
        .get("addresses")
        .and_then(Value::as_array)
        .ok_or("addresses must be an array")?;
    if addresses.is_empty() || addresses.len() > product.max_units as usize {
        return Err(format!(
            "addresses must hold 1 to {} entries",
            product.max_units
        ));
    }
    for a in addresses {
        a.as_str()
            .and_then(|s| s.parse::<Address>().ok())
            .ok_or("every address must be 0x followed by 40 hex digits")?;
    }
    v.get("chain_id")
        .and_then(Value::as_u64)
        .ok_or("chain_id must be an integer")?;
    u32::try_from(addresses.len()).map_err(|_| "too many addresses".into())
}

fn headers_payment(headers: &HeaderMap) -> Option<&HeaderValue> {
    headers.get("PAYMENT-SIGNATURE")
}

/// Axum middleware for paid routes. A no-op unless x402 is configured.
pub async fn require_payment(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let (Some(cfg), Some(facilitator)) = (state.x402.clone(), state.facilitator.clone()) else {
        return next.run(req).await;
    };
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();
    let Some(product) = pricing::product_for(&route, req.method()) else {
        return next.run(req).await;
    };
    let path = req.uri().path().to_string();
    let request_id = req
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.clone())
        .unwrap_or_default();

    // Price the request. A batch is priced from its body, which is buffered
    // and handed on unchanged.
    let (req, units) = if product.max_units > 1 {
        let (parts, body) = req.into_parts();
        let Ok(bytes) = axum::body::to_bytes(body, MAX_PRICED_BODY).await else {
            return crate::error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                "request body is larger than 64 KiB",
            );
        };
        let units = match batch_units(&bytes, product) {
            Ok(u) => u,
            Err(e) => return crate::error(StatusCode::BAD_REQUEST, "invalid_request", &e),
        };
        (Request::from_parts(parts, Body::from(bytes)), units)
    } else {
        (req, 1)
    };

    state.metrics.inc(
        "paralens_x402_requests_total",
        "Requests to paid routes by product and whether they carried a payment",
        &[
            ("product", product.id),
            (
                "paid",
                if headers_payment(req.headers()).is_some() {
                    "yes"
                } else {
                    "no"
                },
            ),
        ],
    );
    let payload = match headers_payment(req.headers()).map(decode_payment) {
        None => return payment_required(&cfg, product, &path, units, None),
        Some(Err(e)) => {
            return crate::error(
                StatusCode::BAD_REQUEST,
                "invalid_payment",
                &format!("PAYMENT-SIGNATURE is not base64 JSON: {e}"),
            )
        }
        Some(Ok(v)) => v,
    };
    let accepts = cfg.accepts_for(product, units);
    let charge = Charge {
        product,
        resource: &path,
        request_id: &request_id,
    };
    let verified = match verify(&state, facilitator.as_ref(), &payload, &accepts, &charge).await {
        Ok(v) => v,
        Err(PayError::Rejected(e)) => {
            return payment_required(&cfg, product, &path, units, Some(&e))
        }
        Err(PayError::Facilitator) => {
            return crate::error(
                StatusCode::BAD_GATEWAY,
                "facilitator_unavailable",
                "payment verification is unavailable; nothing was charged, retry later",
            )
        }
    };
    let resp = next.run(req).await;
    if !resp.status().is_success() {
        let reason = format!("response status {}", resp.status().as_u16());
        not_charged(&state, &verified, &charge, &reason);
        return resp;
    }
    match settle(&state, facilitator.as_ref(), &payload, &verified, &charge).await {
        Ok(s) => {
            let (mut parts, body) = resp.into_parts();
            parts.headers.insert("PAYMENT-RESPONSE", b64(&s));
            Response::from_parts(parts, body)
        }
        Err(Some(s)) => {
            let mut r = payment_required(
                &cfg,
                product,
                &path,
                units,
                Some(s.error_reason.as_deref().unwrap_or("settlement failed")),
            );
            r.headers_mut().insert("PAYMENT-RESPONSE", b64(&s));
            r
        }
        Err(None) => {
            let mut r = payment_required(&cfg, product, &path, units, Some("settlement failed"));
            *r.body_mut() = Body::from(
                r#"{"error":{"code":"settlement_failed","message":"payment could not be settled; nothing was served"}}"#,
            );
            r
        }
    }
}

#[cfg(test)]
pub(crate) use tests::good_payload;

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> X402Config {
        X402Config::base_mainnet(Address::repeat_byte(0x11), "https://api.example")
    }

    pub(crate) fn good_payload(req: &Requirements) -> Value {
        json!({
            "x402Version": 2,
            "accepted": req,
            "payload": {
                "signature": "0x00",
                "authorization": {
                    "from": "0x2222222222222222222222222222222222222222",
                    "to": req.pay_to.to_lowercase(),
                    "value": req.amount,
                    "validAfter": "0", "validBefore": "9999999999", "nonce": "0x00"
                }
            }
        })
    }

    #[test]
    fn requirements_are_base_usdc_exact() {
        let r = &cfg().accepts(10_000, 60)[0];
        let v = serde_json::to_value(r).unwrap();
        assert_eq!(v["scheme"], "exact");
        assert_eq!(v["network"], "eip155:8453");
        assert_eq!(v["amount"], "10000");
        assert_eq!(v["asset"], "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
        assert_eq!(v["extra"], json!({"name": "USD Coin", "version": "2"}));
        assert_eq!(v["maxTimeoutSeconds"], 60);
        assert!(v.get("payTo").is_some());
    }

    #[test]
    fn payloads_must_match_what_was_issued() {
        let r = cfg().accepts(10_000, 60)[0].clone();
        assert!(
            check_payload(&good_payload(&r), &r).is_ok(),
            "addresses compare case-insensitively"
        );
        let mut p = good_payload(&r);
        p["accepted"]["amount"] = json!("1");
        assert!(check_payload(&p, &r).is_err());
        let mut p = good_payload(&r);
        p["payload"]["authorization"]["to"] = json!("0x3333333333333333333333333333333333333333");
        assert!(check_payload(&p, &r).is_err());
        let mut p = good_payload(&r);
        p["x402Version"] = json!(1);
        assert!(check_payload(&p, &r).is_err());
        let mut p = good_payload(&r);
        p["accepted"]["network"] = json!(BASE_SEPOLIA);
        assert!(check_payload(&p, &r).is_err());
    }

    #[test]
    fn the_payload_picks_its_network() {
        let c = X402Config::new(
            vec![
                PaymentOption::base_mainnet(),
                PaymentOption::base_sepolia("USDC", "2"),
            ],
            Address::repeat_byte(0x11),
            "https://api.example",
        );
        let accepts = c.accepts(10_000, 60);
        let p = good_payload(&accepts[1]);
        assert_eq!(select(&p, &accepts).unwrap().network, BASE_SEPOLIA);
        let mut p = good_payload(&accepts[1]);
        p["accepted"]["network"] = json!("eip155:1");
        assert!(select(&p, &accepts)
            .unwrap_err()
            .starts_with("invalid_network"));
    }

    #[test]
    fn cdp_jwts_are_signed_and_bound_to_the_request() {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let seed = [7u8; 32];
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let public = ring::signature::KeyPair::public_key(&pair)
            .as_ref()
            .to_vec();
        let secret =
            base64::engine::general_purpose::STANDARD.encode([&seed[..], &public[..]].concat());
        let key = CdpKey::new("key-id", &secret).unwrap();

        let jwt = key.jwt(
            "POST api.cdp.coinbase.com/platform/v2/x402/verify",
            1_000,
            "ab",
        );
        let parts: Vec<&str> = jwt.split('.').collect();
        let header: Value = serde_json::from_slice(&b64.decode(parts[0]).unwrap()).unwrap();
        let claims: Value = serde_json::from_slice(&b64.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(
            header,
            json!({"alg": "EdDSA", "kid": "key-id", "typ": "JWT", "nonce": "ab"})
        );
        assert_eq!(claims["sub"], "key-id");
        assert_eq!(claims["iss"], "cdp");
        assert_eq!(claims["exp"], 1_120);
        assert_eq!(
            claims["uri"],
            "POST api.cdp.coinbase.com/platform/v2/x402/verify"
        );
        let verifier = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &public);
        let signed = format!("{}.{}", parts[0], parts[1]);
        verifier
            .verify(signed.as_bytes(), &b64.decode(parts[2]).unwrap())
            .unwrap();

        let auth = FacilitatorAuth::Cdp(key);
        let h = auth
            .header(
                "GET",
                "https://api.cdp.coinbase.com/platform/v2/x402/supported",
            )
            .unwrap()
            .unwrap();
        let claims: Value = serde_json::from_slice(
            &b64.decode(h.trim_start_matches("Bearer ").split('.').nth(1).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            claims["uri"],
            "GET api.cdp.coinbase.com/platform/v2/x402/supported"
        );
    }

    #[test]
    fn payai_jwts_are_signed_per_the_protocol() {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let secret = base64::engine::general_purpose::STANDARD.encode(pkcs8.as_ref());
        let key = PayAiKey::new("key-7", &format!("payai_sk_{secret}")).unwrap();
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let public = ring::signature::KeyPair::public_key(&pair)
            .as_ref()
            .to_vec();

        let jwt = key.jwt(1_709_700_000, "550e8400-e29b-41d4-a716-446655440000");
        let parts: Vec<&str> = jwt.split('.').collect();
        let header: Value = serde_json::from_slice(&b64.decode(parts[0]).unwrap()).unwrap();
        let claims: Value = serde_json::from_slice(&b64.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(
            header,
            json!({"alg": "EdDSA", "typ": "JWT", "kid": "key-7"})
        );
        assert_eq!(claims["sub"], "key-7");
        assert_eq!(claims["iss"], "payai-merchant");
        assert_eq!(claims["iat"], 1_709_700_000);
        assert_eq!(claims["exp"], 1_709_700_120);
        let verifier = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &public);
        verifier
            .verify(
                format!("{}.{}", parts[0], parts[1]).as_bytes(),
                &b64.decode(parts[2]).unwrap(),
            )
            .unwrap();

        let id = uuid_v4().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4');
        // PayAI issues PKCS#8 v1 keys (no embedded public key); those must parse too.
        let v1 = [
            vec![
                0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
                0x04, 0x20,
            ],
            vec![7u8; 32],
        ]
        .concat();
        assert!(PayAiKey::new(
            "key-7",
            &base64::engine::general_purpose::STANDARD.encode(&v1)
        )
        .is_ok());
        assert!(PayAiKey::new("", &secret).is_err());
        assert!(PayAiKey::new("key-7", "not-a-key").is_err());
    }

    #[test]
    fn bad_cdp_secrets_are_refused() {
        assert!(CdpKey::new("id", "-----BEGIN EC PRIVATE KEY-----").is_err());
        assert!(CdpKey::new("id", "not base64!").is_err());
        assert!(CdpKey::new("id", "AAAA").is_err());
        let mismatched = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode([1u8; 64])
        };
        assert!(CdpKey::new("id", &mismatched).is_err());
    }

    #[test]
    fn an_authorization_is_claimed_once() {
        let p = Payments::default();
        assert!(p.claim("k", u64::MAX).is_ok());
        assert_eq!(p.claim("k", u64::MAX), Err("payment_in_progress"));
        p.mark_used("k");
        assert_eq!(p.claim("k", u64::MAX), Err("payment_already_used"));
        p.release("k");
        assert!(p.claim("k", u64::MAX).is_ok());
    }

    #[test]
    fn a_restart_keeps_refusing_settled_authorizations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("payments/ledger.jsonl");
        let p = Payments::open(path.clone()).unwrap();
        let mut e = LedgerEntry {
            ts: 1,
            request_id: "r".into(),
            product: "explain_contract".into(),
            resource: "/".into(),
            network: BASE_MAINNET.into(),
            amount_atomic: "10000".into(),
            payer: None,
            transaction: "0xabc".into(),
            outcome: "settled".into(),
            reason: None,
            payment_id: Some("used".into()),
            valid_before: Some(u64::MAX),
        };
        p.record(&e);
        e.payment_id = Some("expired".into());
        e.valid_before = Some(1);
        p.record(&e);
        let p = Payments::open(path).unwrap();
        assert_eq!(p.claim("used", u64::MAX), Err("payment_already_used"));
        assert!(p.claim("expired", u64::MAX).is_ok());
    }

    #[test]
    fn batches_are_priced_from_valid_bodies_only() {
        let a = "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913";
        let ok = json!({"chain_id": 8453, "addresses": [a, a, a]}).to_string();
        assert_eq!(
            batch_units(ok.as_bytes(), &pricing::EXPLAIN_CONTRACTS_BATCH),
            Ok(3)
        );
        let bad = json!({"chain_id": 8453, "addresses": ["0x12"]}).to_string();
        assert!(batch_units(bad.as_bytes(), &pricing::EXPLAIN_CONTRACTS_BATCH).is_err());
        let many = json!({"chain_id": 8453, "addresses": vec![a; 26]}).to_string();
        assert!(batch_units(many.as_bytes(), &pricing::EXPLAIN_CONTRACTS_BATCH).is_err());
    }

    #[test]
    fn the_402_names_the_service_and_its_bazaar_input() {
        let b = payment_required_body(
            &cfg(),
            &pricing::ANALYZE_TRANSACTION,
            "/v1/transactions/1/0xab",
            1,
            None,
        );
        assert_eq!(b["resource"]["serviceName"], "ParaLens");
        assert_eq!(b["accepts"][0]["amount"], "20000");
        assert_eq!(b["accepts"][0]["maxTimeoutSeconds"], 180);
        assert_eq!(b["extensions"]["bazaar"]["info"]["input"]["method"], "GET");
        assert_eq!(
            b["extensions"]["bazaar"]["routeTemplate"],
            "/v1/transactions/:chain/:hash"
        );
        assert!(b["resource"]["tags"].as_array().unwrap().len() <= 5);
    }
}
