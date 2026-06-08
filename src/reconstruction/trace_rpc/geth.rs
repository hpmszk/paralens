use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use alloy_primitives::{Address, B256, I256, U256};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use crate::datastore::DataStore;
use crate::l1_evidence::{BalanceDiff, NativeBalanceDelta};
use crate::reconstruction::trace_rpc::normalize::{normalize_call_frame, NormalizedCallFrame};
use crate::reconstruction::trace_rpc::schema::{JsonRpcEnvelope, RpcCallFrame};

use super::{ProviderId, TraceError, TraceRpc};

#[derive(Debug, Clone)]
pub struct GethTraceClient {
    http: reqwest::Client,
    url: String,
    provider_id: ProviderId,
    store: Option<Arc<DataStore>>,
}

#[derive(Debug, Deserialize)]
struct JsonRpcErrorEnvelope {
    error: Option<JsonRpcError>,
}

#[derive(Debug, Deserialize)]
struct JsonRpcError {
    code: i64,
    message: String,
}

/// Resolves the JSON-RPC HTTP `POST` URL for Geth `debug_traceTransaction` (e.g. `callTracer` + `withLog`).
///
/// # Precedence
///
/// 1. **`TRACE_RPC_URL`** — full URL. Example: `https://mainnet.chainnodes.org/<api-key>` (key is
///    the last path segment).
/// 2. **`CHAINNODES_API_KEY`** with optional **`CHAINNODES_RPC_BASE`** (default
///    `https://mainnet.chainnodes.org`) — builds `{base}/{key}`.
///
/// **`ETH_RPC_URL` is not read.** Public `eth_*` hosts (Infura, Alchemy, most providers) do not
/// expose the `debug_*` API; use a Geth-compatible debug host (Chainnodes for Ethereum mainnet).
pub fn trace_rpc_url_from_env() -> Option<String> {
    if let Ok(u) = std::env::var("TRACE_RPC_URL") {
        let u = u.trim();
        if !u.is_empty() {
            return Some(u.to_string());
        }
    }
    let key = std::env::var("CHAINNODES_API_KEY").ok()?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let base = std::env::var("CHAINNODES_RPC_BASE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://mainnet.chainnodes.org".to_string());
    let base = base.trim_end_matches('/');
    Some(format!("{base}/{key}"))
}

impl GethTraceClient {
    pub fn new(url: impl Into<String>, provider_id: ProviderId) -> Result<Self, TraceError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            url: url.into(),
            provider_id,
            store: None,
        })
    }

    pub fn with_store(mut self, store: Option<Arc<DataStore>>) -> Self {
        self.store = store;
        self
    }

    pub fn from_env() -> Result<Self, TraceError> {
        let url = trace_rpc_url_from_env().ok_or(TraceError::MissingUrl)?;
        let provider_id = std::env::var("TRACE_PROVIDER_ID")
            .ok()
            .map(|v| ProviderId::from_env_value(&v))
            .unwrap_or(ProviderId::Chainnodes);
        Self::new(url, provider_id)
    }

    async fn trace_once(&self, tx_hash: B256) -> Result<NormalizedCallFrame, TraceError> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "debug_traceTransaction",
            "params": [
                format!("{:#x}", tx_hash),
                {
                    "tracer": "callTracer",
                    "tracerConfig": {
                        "withLog": true
                    }
                }
            ]
        });

        let bytes = if let Some(store) = &self.store {
            if let Ok(Some(cached)) = store.load_trace_response_bytes(tx_hash) {
                cached
            } else {
                let bytes = self
                    .http
                    .post(&self.url)
                    .json(&body)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?;
                let _ = store.store_trace_exchange("chainnodes", tx_hash, &body, &bytes);
                bytes.to_vec()
            }
        } else {
            self.http
                .post(&self.url)
                .json(&body)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?
                .to_vec()
        };

        if let Ok(err) = serde_json::from_slice::<JsonRpcErrorEnvelope>(&bytes) {
            if let Some(error) = err.error {
                return Err(TraceError::JsonRpc {
                    code: error.code,
                    message: error.message,
                });
            }
        }

        let envelope: JsonRpcEnvelope<RpcCallFrame> = serde_json::from_slice(&bytes)?;
        Ok(normalize_call_frame(envelope.into_result()))
    }

    /// Fetch `prestateTracer` with `diffMode: true` for ground-truth balance diffs.
    pub async fn prestate_diff(&self, tx_hash: B256) -> Result<BalanceDiff, TraceError> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "debug_traceTransaction",
            "params": [
                format!("{:#x}", tx_hash),
                {
                    "tracer": "prestateTracer",
                    "tracerConfig": {
                        "diffMode": true
                    }
                }
            ]
        });

        let bytes = if let Some(store) = &self.store {
            if let Ok(Some(cached)) = store.load_prestate_response_bytes(tx_hash) {
                cached
            } else {
                let bytes = self
                    .http
                    .post(&self.url)
                    .json(&body)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?;
                let _ = store.store_prestate_exchange("chainnodes", tx_hash, &body, &bytes);
                bytes.to_vec()
            }
        } else {
            self.http
                .post(&self.url)
                .json(&body)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?
                .to_vec()
        };

        if let Ok(err) = serde_json::from_slice::<JsonRpcErrorEnvelope>(&bytes) {
            if let Some(error) = err.error {
                return Err(TraceError::JsonRpc {
                    code: error.code,
                    message: error.message,
                });
            }
        }

        let envelope: JsonRpcEnvelope<PrestateDiffResult> = serde_json::from_slice(&bytes)?;
        let result = envelope.into_result();
        Ok(parse_prestate_diff(&result))
    }
}

/// Geth `prestateTracer` with `diffMode: true` returns `{ pre: { addr: { balance, ... } }, post: { addr: { balance, ... } } }`.
#[derive(Debug, Deserialize)]
struct PrestateDiffResult {
    #[serde(default)]
    pre: BTreeMap<Address, PrestateAccount>,
    #[serde(default)]
    post: BTreeMap<Address, PrestateAccount>,
}

#[derive(Debug, Deserialize)]
struct PrestateAccount {
    #[serde(default, deserialize_with = "deserialize_u256_hex")]
    balance: Option<U256>,
    // nonce, code, storage fields are present but unused for now
}

fn deserialize_u256_hex<'de, D>(deserializer: D) -> Result<Option<U256>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt: Option<String> = Option::deserialize(deserializer)?;
    match opt {
        None => Ok(None),
        Some(s) => {
            let s = s.trim_start_matches("0x");
            U256::from_str_radix(s, 16)
                .map(Some)
                .map_err(serde::de::Error::custom)
        }
    }
}

fn parse_prestate_diff(result: &PrestateDiffResult) -> BalanceDiff {
    let mut native = BTreeMap::new();
    let all_addresses: std::collections::BTreeSet<&Address> = result
        .pre
        .keys()
        .chain(result.post.keys())
        .collect();

    for address in all_addresses {
        let pre_balance = result
            .pre
            .get(address)
            .and_then(|a| a.balance)
            .unwrap_or(U256::ZERO);
        let post_balance = result
            .post
            .get(address)
            .and_then(|a| a.balance)
            .unwrap_or(U256::ZERO);

        if pre_balance == post_balance {
            continue;
        }

        let signed_delta = if post_balance >= pre_balance {
            I256::try_from(post_balance - pre_balance).unwrap_or(I256::MAX)
        } else {
            I256::try_from(pre_balance - post_balance)
                .unwrap_or(I256::MAX)
                .checked_neg()
                .unwrap_or(I256::MIN)
        };

        native.insert(
            *address,
            NativeBalanceDelta {
                address: *address,
                pre: pre_balance,
                post: post_balance,
                signed_delta,
            },
        );
    }

    BalanceDiff { native }
}

#[async_trait]
impl TraceRpc for GethTraceClient {
    async fn trace_transaction(&self, tx_hash: B256) -> Result<NormalizedCallFrame, TraceError> {
        const BACKOFFS: [Duration; 5] = [
            Duration::from_millis(250),
            Duration::from_millis(500),
            Duration::from_secs(1),
            Duration::from_secs(2),
            Duration::from_secs(5),
        ];

        let mut last_err = None;
        for (attempt, delay) in BACKOFFS.iter().enumerate() {
            match self.trace_once(tx_hash).await {
                Ok(frame) => return Ok(frame),
                Err(err @ TraceError::JsonRpc { .. }) => return Err(err),
                Err(err) => {
                    last_err = Some(err);
                    if attempt + 1 < BACKOFFS.len() {
                        tokio::time::sleep(*delay).await;
                    }
                }
            }
        }
        Err(last_err.unwrap_or(TraceError::Timeout))
    }

    fn provider_id(&self) -> ProviderId {
        self.provider_id.clone()
    }
}
