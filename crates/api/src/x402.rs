//! x402 v2, `exact` scheme on Base (`docs/architecture/delivery.md`).
//!
//! Flow: no `PAYMENT-SIGNATURE` → 402 with `PAYMENT-REQUIRED`. With one:
//! local checks, facilitator `/verify`, build the response, then `/settle`.
//! A failed response is returned uncharged; a failed settle withholds the body.

use std::sync::Arc;
use std::time::Duration;

use alloy_primitives::Address;
use async_trait::async_trait;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::AppState;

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
pub const DEFAULT_PRICE_ATOMIC: &str = "10000";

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

#[derive(Debug, Clone)]
pub struct X402Config {
    pub network: String,
    pub asset: Address,
    pub pay_to: Address,
    pub amount: String,
    pub domain_name: String,
    pub domain_version: String,
    /// Public origin used in `resource.url`, e.g. `https://api.paralens.ai`.
    pub public_url: String,
}

impl X402Config {
    /// Base mainnet USDC with the verified domain.
    #[must_use]
    pub fn base_mainnet(pay_to: Address, amount: &str, public_url: &str) -> Self {
        Self {
            network: BASE_MAINNET.into(),
            asset: BASE_USDC,
            pay_to,
            amount: amount.into(),
            domain_name: "USD Coin".into(),
            domain_version: "2".into(),
            public_url: public_url.trim_end_matches('/').into(),
        }
    }

    #[must_use]
    pub fn requirements(&self) -> Requirements {
        Requirements {
            scheme: "exact".into(),
            network: self.network.clone(),
            amount: self.amount.clone(),
            asset: self.asset.to_checksum(None),
            pay_to: self.pay_to.to_checksum(None),
            max_timeout_seconds: 60,
            extra: Extra {
                name: self.domain_name.clone(),
                version: self.domain_version.clone(),
            },
        }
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

/// A facilitator over HTTP.
pub struct HttpFacilitator {
    http: reqwest::Client,
    base: String,
    auth: Option<String>,
}

impl HttpFacilitator {
    #[must_use]
    pub fn new(base: &str, auth: Option<String>) -> Self {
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
        let mut r = self.http.post(format!("{}/{path}", self.base)).json(&body);
        if let Some(a) = &self.auth {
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
    /// Transport or parse failure.
    pub async fn supported(&self) -> Result<Value, String> {
        let mut r = self.http.get(format!("{}/supported", self.base));
        if let Some(a) = &self.auth {
            r = r.header("Authorization", a);
        }
        let resp = r.send().await.map_err(|e| e.without_url().to_string())?;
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

fn b64(v: &impl Serialize) -> HeaderValue {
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
        return Err("x402Version must be 2".into());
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
        return Err("accepted amount does not match".into());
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

fn payment_required(cfg: &X402Config, path: &str, error: Option<String>) -> Response {
    let mut body = json!({
        "x402Version": VERSION,
        "resource": {
            "url": format!("{}{path}", cfg.public_url),
            "description": "ParaLens contract explanation",
            "mimeType": "application/json",
        },
        "accepts": [cfg.requirements()],
    });
    if let Some(e) = error {
        body["error"] = Value::String(e);
    }
    let mut resp = (StatusCode::PAYMENT_REQUIRED, axum::Json(body.clone())).into_response();
    resp.headers_mut().insert("PAYMENT-REQUIRED", b64(&body));
    resp
}

fn decode_header(headers: &HeaderMap) -> Option<Result<Value, String>> {
    let raw = headers.get("PAYMENT-SIGNATURE")?;
    Some(
        raw.to_str()
            .map_err(|e| e.to_string())
            .and_then(|s| {
                base64::engine::general_purpose::STANDARD
                    .decode(s.trim())
                    .map_err(|e| e.to_string())
            })
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string())),
    )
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
    let path = req.uri().path().to_string();
    let payload = match decode_header(req.headers()) {
        None => return payment_required(&cfg, &path, None),
        Some(Err(e)) => {
            return crate::error(
                StatusCode::BAD_REQUEST,
                "invalid_payment",
                &format!("PAYMENT-SIGNATURE: {e}"),
            )
        }
        Some(Ok(v)) => v,
    };
    let requirements = cfg.requirements();
    if let Err(e) = check_payload(&payload, &requirements) {
        state.metrics.inc(
            "paralens_x402_rejected_total",
            "Paid requests rejected before or at verify",
            &[],
        );
        return payment_required(&cfg, &path, Some(e));
    }
    match facilitator.verify(&payload, &requirements).await {
        Ok(v) if v.is_valid => {}
        Ok(v) => {
            state.metrics.inc(
                "paralens_x402_rejected_total",
                "Paid requests rejected before or at verify",
                &[],
            );
            return payment_required(
                &cfg,
                &path,
                Some(v.invalid_reason.unwrap_or_else(|| "invalid".into())),
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "x402 verify failed");
            return crate::error(
                StatusCode::BAD_GATEWAY,
                "facilitator_unavailable",
                "payment verification is unavailable",
            );
        }
    }
    let resp = next.run(req).await;
    if !resp.status().is_success() {
        // Nothing to charge for.
        return resp;
    }
    let mut settled = facilitator.settle(&payload, &requirements).await;
    if matches!(&settled, Ok(s) if !s.success && s.error_reason.as_deref() == Some("settlement_pending"))
    {
        settled = facilitator.settle(&payload, &requirements).await;
    }
    match settled {
        Ok(s) if s.success => {
            state.metrics.inc(
                "paralens_x402_settlements_total",
                "x402 settle outcomes",
                &[("outcome", "settled")],
            );
            let (mut parts, body) = resp.into_parts();
            parts.headers.insert("PAYMENT-RESPONSE", b64(&s));
            Response::from_parts(parts, body)
        }
        Ok(s) => {
            state.metrics.inc(
                "paralens_x402_settlements_total",
                "x402 settle outcomes",
                &[("outcome", "failed")],
            );
            let mut r = payment_required(
                &cfg,
                &path,
                Some(
                    s.error_reason
                        .clone()
                        .unwrap_or_else(|| "settlement failed".into()),
                ),
            );
            r.headers_mut().insert("PAYMENT-RESPONSE", b64(&s));
            r
        }
        Err(e) => {
            state.metrics.inc(
                "paralens_x402_settlements_total",
                "x402 settle outcomes",
                &[("outcome", "failed")],
            );
            tracing::warn!(error = %e, "x402 settle failed");
            let mut r = payment_required(&cfg, &path, Some("settlement failed".into()));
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
        X402Config::base_mainnet(Address::repeat_byte(0x11), "10000", "https://api.example")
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
        let r = cfg().requirements();
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["scheme"], "exact");
        assert_eq!(v["network"], "eip155:8453");
        assert_eq!(v["asset"], "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
        assert_eq!(v["extra"], json!({"name": "USD Coin", "version": "2"}));
        assert_eq!(v["maxTimeoutSeconds"], 60);
        assert!(v.get("payTo").is_some());
    }

    #[test]
    fn payloads_must_match_what_was_issued() {
        let r = cfg().requirements();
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
}
