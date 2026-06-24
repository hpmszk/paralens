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

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn explicit_trace_provider_id_from_env() -> Option<ProviderId> {
    non_empty_env("TRACE_PROVIDER_ID").map(|v| ProviderId::from_env_value(&v))
}

fn chainnodes_url_from_env() -> Option<String> {
    if let Some(u) = non_empty_env("TRACE_RPC_URL") {
        return Some(u);
    }
    let key = non_empty_env("CHAINNODES_API_KEY")?;
    let base = non_empty_env("CHAINNODES_RPC_BASE")
        .unwrap_or_else(|| "https://mainnet.chainnodes.org".to_string());
    let base = base.trim_end_matches('/');
    Some(format!("{base}/{key}"))
}

/// Resolves the JSON-RPC HTTP `POST` URL for Geth `debug_traceTransaction`.
///
/// # Precedence
///
/// When **`TRACE_PROVIDER_ID`** is set, the matching provider URL is used so both Chainnodes and
/// QuickNode can stay configured in `.env` and you switch with one variable:
///
/// - `quicknode` → **`QUICKNODE_RPC_URL`**
/// - `chainnodes` → **`TRACE_RPC_URL`** or **`CHAINNODES_API_KEY`**
///
/// When **`TRACE_PROVIDER_ID`** is unset: `TRACE_RPC_URL`, then `QUICKNODE_RPC_URL`, then
/// `CHAINNODES_API_KEY`.
///
/// **`ETH_RPC_URL` is not read.** Standard `eth_*` hosts do not expose `debug_traceTransaction`.
pub fn trace_rpc_url_from_env() -> Option<String> {
    if let Some(provider) = explicit_trace_provider_id_from_env() {
        return match provider {
            ProviderId::QuickNode => non_empty_env("QUICKNODE_RPC_URL"),
            ProviderId::Chainnodes => chainnodes_url_from_env(),
            _ => non_empty_env("TRACE_RPC_URL")
                .or_else(|| non_empty_env("QUICKNODE_RPC_URL"))
                .or_else(chainnodes_url_from_env),
        };
    }

    non_empty_env("TRACE_RPC_URL")
        .or_else(|| non_empty_env("QUICKNODE_RPC_URL"))
        .or_else(chainnodes_url_from_env)
}

/// Infers the trace provider from a URL hostname when `TRACE_PROVIDER_ID` is unset.
pub fn infer_provider_from_url(url: &str) -> ProviderId {
    let lower = url.to_ascii_lowercase();
    if lower.contains("quiknode.pro") || lower.contains("quicknode.com") {
        ProviderId::QuickNode
    } else if lower.contains("chainnodes.org") {
        ProviderId::Chainnodes
    } else if lower.contains("alchemy.com") {
        ProviderId::Alchemy
    } else {
        ProviderId::Chainnodes
    }
}

/// Resolves the trace provider for a concrete RPC URL.
///
/// Honors `TRACE_PROVIDER_ID` when set; otherwise infers from the URL hostname.
pub fn trace_provider_id_for_url(url: &str) -> ProviderId {
    if let Ok(value) = std::env::var("TRACE_PROVIDER_ID") {
        let value = value.trim();
        if !value.is_empty() {
            return ProviderId::from_env_value(value);
        }
    }
    infer_provider_from_url(url)
}

/// Resolves the trace provider from env, inferring from the configured RPC URL when needed.
pub fn trace_provider_id_from_env() -> ProviderId {
    if let Some(id) = explicit_trace_provider_id_from_env() {
        return id;
    }
    trace_rpc_url_from_env()
        .map(|url| infer_provider_from_url(&url))
        .unwrap_or(ProviderId::Chainnodes)
}

fn trace_http_timeout(provider_id: &ProviderId) -> Duration {
    match provider_id {
        ProviderId::QuickNode => Duration::from_secs(150),
        _ => Duration::from_secs(60),
    }
}

fn call_tracer_options(provider_id: &ProviderId) -> serde_json::Value {
    match provider_id {
        // Chainnodes: callTracer + withLog for frame-local log attribution.
        ProviderId::Chainnodes => json!({
            "tracer": "callTracer",
            "tracerConfig": {
                "withLog": true
            }
        }),
        // QuickNode: full call tree + frame logs (withLog required for log attribution).
        ProviderId::QuickNode => json!({
            "tracer": "callTracer",
            "tracerConfig": {
                "onlyTopCall": false,
                "withLog": true
            },
            "timeout": "120s"
        }),
        _ => json!({
            "tracer": "callTracer",
            "tracerConfig": {
                "withLog": true
            }
        }),
    }
}

fn prestate_tracer_options(provider_id: &ProviderId) -> serde_json::Value {
    match provider_id {
        ProviderId::QuickNode => json!({
            "tracer": "prestateTracer",
            "tracerConfig": {
                "diffMode": true
            },
            "timeout": "120s"
        }),
        _ => json!({
            "tracer": "prestateTracer",
            "tracerConfig": {
                "diffMode": true
            }
        }),
    }
}

impl GethTraceClient {
    pub fn new(url: impl Into<String>, provider_id: ProviderId) -> Result<Self, TraceError> {
        let timeout = trace_http_timeout(&provider_id);
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(timeout)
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
        let provider_id = trace_provider_id_from_env();
        Self::new(url, provider_id)
    }

    async fn trace_once(&self, tx_hash: B256) -> Result<NormalizedCallFrame, TraceError> {
        // #region agent log
        {
            use crate::agent_debug;
            agent_debug::log(
                "H2",
                "geth.rs:trace_once",
                "stage start: callTracer RPC",
                serde_json::json!({
                    "tx": format!("{tx_hash:#x}"),
                    "provider": format!("{:?}", self.provider_id),
                }),
            );
        }
        // #endregion
        let tracer_opts = call_tracer_options(&self.provider_id);
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "debug_traceTransaction",
            "params": [
                format!("{:#x}", tx_hash),
                tracer_opts
            ]
        });

        let bytes = if let Some(store) = &self.store {
            if let Ok(Some(cached)) = store.load_trace_response_bytes(tx_hash, &body) {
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
                let _ = store.store_trace_exchange(
                    self.provider_id.store_slug(),
                    tx_hash,
                    &body,
                    &bytes,
                );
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
        let frame = normalize_call_frame(envelope.into_result());
        // #region agent log
        {
            use crate::agent_debug;
            agent_debug::log(
                "H2",
                "geth.rs:trace_once",
                "stage done: callTracer RPC",
                serde_json::json!({ "bytes": bytes.len() }),
            );
        }
        // #endregion
        Ok(frame)
    }

    /// Fetch `prestateTracer` with `diffMode: true` for ground-truth balance diffs.
    pub async fn prestate_diff(&self, tx_hash: B256) -> Result<BalanceDiff, TraceError> {
        let tracer_opts = prestate_tracer_options(&self.provider_id);
        let body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "debug_traceTransaction",
            "params": [
                format!("{:#x}", tx_hash),
                tracer_opts
            ]
        });

        let bytes = if let Some(store) = &self.store {
            if let Ok(Some(cached)) = store.load_prestate_response_bytes(tx_hash, &body) {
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
                let _ = store.store_prestate_exchange(
                    self.provider_id.store_slug(),
                    tx_hash,
                    &body,
                    &bytes,
                );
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    struct EnvGuard {
        _lock: MutexGuard<'static, ()>,
        saved: Vec<(String, Option<String>)>,
    }

    impl EnvGuard {
        fn new(vars: &[(&str, Option<&str>)]) -> Self {
            let lock = ENV_TEST_LOCK.lock().unwrap();
            let mut saved = Vec::new();
            for (key, value) in vars {
                saved.push(((*key).to_string(), std::env::var(key).ok()));
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
            Self {
                _lock: lock,
                saved,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(v) => std::env::set_var(&key, v),
                    None => std::env::remove_var(&key),
                }
            }
        }
    }

    static ENV_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn quicknode_url_is_resolved_from_env() {
        let _guard = EnvGuard::new(&[
            ("TRACE_RPC_URL", None),
            ("QUICKNODE_RPC_URL", Some("https://foo.ethereum-mainnet.quiknode.pro/token/")),
            ("CHAINNODES_API_KEY", None),
        ]);
        assert_eq!(
            trace_rpc_url_from_env().as_deref(),
            Some("https://foo.ethereum-mainnet.quiknode.pro/token/")
        );
    }

    #[test]
    fn trace_rpc_url_takes_precedence_over_quicknode_when_provider_unset() {
        let _guard = EnvGuard::new(&[
            (
                "TRACE_RPC_URL",
                Some("https://mainnet.chainnodes.org/abc"),
            ),
            ("QUICKNODE_RPC_URL", Some("https://foo.quiknode.pro/token/")),
            ("TRACE_PROVIDER_ID", None),
            ("CHAINNODES_API_KEY", None),
        ]);
        assert_eq!(
            trace_rpc_url_from_env().as_deref(),
            Some("https://mainnet.chainnodes.org/abc")
        );
    }

    #[test]
    fn trace_provider_id_selects_quicknode_when_both_urls_configured() {
        let _guard = EnvGuard::new(&[
            (
                "TRACE_RPC_URL",
                Some("https://mainnet.chainnodes.org/abc"),
            ),
            (
                "QUICKNODE_RPC_URL",
                Some("https://foo.ethereum-mainnet.quiknode.pro/token/"),
            ),
            ("TRACE_PROVIDER_ID", Some("quicknode")),
            ("CHAINNODES_API_KEY", None),
        ]);
        assert_eq!(
            trace_rpc_url_from_env().as_deref(),
            Some("https://foo.ethereum-mainnet.quiknode.pro/token/")
        );
        assert_eq!(trace_provider_id_from_env(), ProviderId::QuickNode);
    }

    #[test]
    fn infers_quicknode_provider_from_url() {
        assert_eq!(
            infer_provider_from_url("https://foo.ethereum-mainnet.quiknode.pro/token/"),
            ProviderId::QuickNode
        );
        assert_eq!(
            trace_provider_id_for_url("https://foo.ethereum-mainnet.quiknode.pro/token/"),
            ProviderId::QuickNode
        );
    }

    #[test]
    fn trace_provider_id_honors_explicit_env_override() {
        let _guard = EnvGuard::new(&[("TRACE_PROVIDER_ID", Some("chainnodes"))]);
        assert_eq!(
            trace_provider_id_for_url("https://foo.ethereum-mainnet.quiknode.pro/token/"),
            ProviderId::Chainnodes
        );
    }

    #[test]
    fn quicknode_call_tracer_includes_timeout() {
        let opts = call_tracer_options(&ProviderId::QuickNode);
        assert_eq!(opts["tracer"], "callTracer");
        assert_eq!(opts["timeout"], "120s");
        assert_eq!(opts["tracerConfig"]["onlyTopCall"], false);
        assert_eq!(opts["tracerConfig"]["withLog"], true);
    }
}
