use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use alloy_primitives::{Address, B256, U256};

use crate::datastore::DataStore;
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::RwLock;

use crate::reconstruction::boundary::{sort_logs_by_index, RawLog, RawTransaction};
use crate::reconstruction::error::ReconstructionError;
use crate::reconstruction::ingestion::{ChainId, ChainProvider};
use crate::reconstruction::trace_rpc::{
    synthesize_raw_traces, trace_provider_id_for_url, trace_rpc_url_from_env, GethTraceClient,
    NormalizedCallFrame, ProviderId, TraceError, TraceRpc,
};

#[derive(Debug, Clone)]
pub struct ChainnodesProvider {
    http: reqwest::Client,
    url: String,
    chain_id: ChainId,
    provider_id: ProviderId,
    trace: GethTraceClient,
    trace_cache: Arc<RwLock<HashMap<B256, NormalizedCallFrame>>>,
    store: Option<Arc<DataStore>>,
}

#[derive(Debug, Deserialize)]
struct RpcResponse<T> {
    result: Option<T>,
    error: Option<RpcError>,
}

#[derive(Debug, Deserialize)]
struct RpcError {
    code: i64,
    message: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RpcTransaction {
    hash: String,
    from: String,
    to: Option<String>,
    value: String,
    block_number: Option<String>,
    transaction_index: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RpcReceipt {
    status: Option<String>,
    gas_used: String,
    effective_gas_price: Option<String>,
    block_number: Option<String>,
    logs: Vec<RpcLog>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RpcLog {
    address: String,
    topics: Vec<String>,
    data: String,
    log_index: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RpcBlock {
    base_fee_per_gas: Option<String>,
    miner: Option<String>,
}

impl ChainnodesProvider {
    pub fn new(url: impl Into<String>, chain_id: ChainId) -> Result<Self, ReconstructionError> {
        Self::new_with_store(url, chain_id, None)
    }

    pub fn new_with_store(
        url: impl Into<String>,
        chain_id: ChainId,
        store: Option<Arc<DataStore>>,
    ) -> Result<Self, ReconstructionError> {
        let url = url.into();
        let provider_id = trace_provider_id_for_url(&url);
        let timeout = match &provider_id {
            ProviderId::QuickNode => Duration::from_secs(150),
            _ => Duration::from_secs(60),
        };
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(timeout)
            .build()
            .map_err(TraceError::from)?;
        let trace =
            GethTraceClient::new(url.clone(), provider_id.clone())?.with_store(store.clone());
        Ok(Self {
            http,
            url,
            chain_id,
            provider_id,
            trace,
            trace_cache: Arc::new(RwLock::new(HashMap::new())),
            store,
        })
    }

    pub fn from_env(chain_id: ChainId) -> Result<Self, ReconstructionError> {
        let url = trace_rpc_url_from_env().ok_or(TraceError::MissingUrl)?;
        Self::new(url, chain_id)
    }

    pub fn from_env_with_store(
        chain_id: ChainId,
        store: Option<Arc<DataStore>>,
    ) -> Result<Self, ReconstructionError> {
        let url = trace_rpc_url_from_env().ok_or(TraceError::MissingUrl)?;
        Self::new_with_store(url, chain_id, store)
    }

    pub fn with_store(
        mut self,
        store: Option<Arc<DataStore>>,
    ) -> Result<Self, ReconstructionError> {
        self.store = store.clone();
        self.trace =
            GethTraceClient::new(self.url.clone(), self.provider_id.clone())?.with_store(store);
        Ok(self)
    }

    async fn post_rpc<T: DeserializeOwned>(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<T, ReconstructionError> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params.clone(),
        });
        if let Some(store) = &self.store {
            if let Ok(Some(cached)) = store.load_rpc_response_value(method, &params).await {
                let response: RpcResponse<T> =
                    serde_json::from_value(cached).map_err(TraceError::from)?;
                if let Some(error) = response.error {
                    return Err(TraceError::JsonRpc {
                        code: error.code,
                        message: error.message,
                    }
                    .into());
                }
                return response.result.ok_or(TraceError::Empty.into());
            }
        }

        let bytes = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(TraceError::from)?
            .error_for_status()
            .map_err(TraceError::from)?
            .bytes()
            .await
            .map_err(TraceError::from)?;

        if let Some(store) = &self.store {
            let _ = store
                .store_rpc_exchange(
                    self.provider_id.store_slug(),
                    method,
                    &params,
                    &body,
                    &bytes,
                )
                .await;
        }

        let response: RpcResponse<T> = serde_json::from_slice(&bytes).map_err(TraceError::from)?;
        if let Some(error) = response.error {
            return Err(TraceError::JsonRpc {
                code: error.code,
                message: error.message,
            }
            .into());
        }
        response.result.ok_or(TraceError::Empty.into())
    }

    async fn rpc_transaction(&self, tx_hash: B256) -> Result<RpcTransaction, ReconstructionError> {
        self.post_rpc(
            "eth_getTransactionByHash",
            json!([format!("{:#x}", tx_hash)]),
        )
        .await
    }

    async fn rpc_receipt(&self, tx_hash: B256) -> Result<RpcReceipt, ReconstructionError> {
        self.post_rpc(
            "eth_getTransactionReceipt",
            json!([format!("{:#x}", tx_hash)]),
        )
        .await
    }

    async fn rpc_block(&self, block_number: u64) -> Result<RpcBlock, ReconstructionError> {
        self.post_rpc(
            "eth_getBlockByNumber",
            json!([format!("0x{block_number:x}"), false]),
        )
        .await
    }

    async fn cached_trace(
        &self,
        tx_hash: B256,
    ) -> Result<NormalizedCallFrame, ReconstructionError> {
        if let Some(root) = self.trace_cache.read().await.get(&tx_hash).cloned() {
            return Ok(root);
        }
        let root = self.trace.trace_transaction(tx_hash).await?;
        self.trace_cache.write().await.insert(tx_hash, root.clone());
        Ok(root)
    }

    /// Fetch `prestateTracer` with `diffMode: true` for ground-truth balance diffs.
    pub async fn fetch_prestate_diff_inner(
        &self,
        tx_hash: B256,
    ) -> Result<crate::l1_evidence::BalanceDiff, ReconstructionError> {
        // #region agent log
        {
            use crate::agent_debug;
            agent_debug::log(
                "H1",
                "chainnodes.rs:fetch_prestate_diff",
                "stage start: prestateTracer RPC",
                serde_json::json!({ "tx": format!("{tx_hash:#x}") }),
            );
        }
        // #endregion
        let result = self
            .trace
            .prestate_diff(tx_hash)
            .await
            .map_err(ReconstructionError::from);
        // #region agent log
        {
            use crate::agent_debug;
            agent_debug::log(
                "H1",
                "chainnodes.rs:fetch_prestate_diff",
                "stage done: prestateTracer RPC",
                serde_json::json!({ "ok": result.is_ok() }),
            );
        }
        // #endregion
        result
    }
}

#[async_trait]
impl ChainProvider for ChainnodesProvider {
    fn chain_id(&self) -> ChainId {
        self.chain_id
    }

    fn provider_id(&self) -> ProviderId {
        self.provider_id.clone()
    }

    async fn fetch_transaction(
        &self,
        tx_hash: B256,
    ) -> Result<RawTransaction, ReconstructionError> {
        // #region agent log
        {
            use crate::agent_debug;
            agent_debug::log(
                "H2",
                "chainnodes.rs:fetch_transaction",
                "stage start: try_join tx+receipt+trace",
                serde_json::json!({ "tx": format!("{tx_hash:#x}") }),
            );
        }
        // #endregion
        let (tx, receipt, root) = tokio::try_join!(
            self.rpc_transaction(tx_hash),
            self.rpc_receipt(tx_hash),
            self.cached_trace(tx_hash),
        )?;

        let parsed_hash = B256::from_str(&tx.hash)
            .map_err(|err| ReconstructionError::Provider(format!("invalid tx hash: {err}")))?;
        if parsed_hash != tx_hash {
            return Err(ReconstructionError::Provider(format!(
                "RPC returned mismatched transaction hash: expected {tx_hash:#x}, got {parsed_hash:#x}"
            )));
        }

        let block_number = tx
            .block_number
            .as_deref()
            .or(receipt.block_number.as_deref())
            .map(parse_u64_hex)
            .transpose()?
            .ok_or(ReconstructionError::TransactionNotFound(tx_hash))?;
        let block = self.rpc_block(block_number).await?;

        let mut logs = receipt
            .logs
            .into_iter()
            .map(raw_log_from_rpc)
            .collect::<Result<Vec<_>, _>>()?;
        sort_logs_by_index(&mut logs);

        Ok(RawTransaction {
            hash: tx_hash,
            block_number,
            tx_index: tx
                .transaction_index
                .as_deref()
                .map(parse_u32_hex)
                .transpose()?
                .unwrap_or(0),
            from: parse_address(&tx.from)?,
            to: tx.to.as_deref().map(parse_address).transpose()?,
            value: parse_u256_hex(&tx.value)?,
            gas_used: parse_u256_hex(&receipt.gas_used)?,
            effective_gas_price: receipt
                .effective_gas_price
                .as_deref()
                .map(parse_u256_hex)
                .transpose()?
                .unwrap_or(U256::ZERO),
            base_fee: block
                .base_fee_per_gas
                .as_deref()
                .map(parse_u256_hex)
                .transpose()?,
            miner: block.miner.as_deref().map(parse_address).transpose()?,
            status: receipt
                .status
                .as_deref()
                .map(parse_u8_hex)
                .transpose()?
                .unwrap_or(0),
            traces: synthesize_raw_traces(&root),
            logs,
        })
    }

    async fn fetch_trace(&self, tx_hash: B256) -> Result<NormalizedCallFrame, ReconstructionError> {
        self.cached_trace(tx_hash).await
    }

    async fn fetch_prestate_diff(
        &self,
        tx_hash: B256,
    ) -> Result<Option<crate::l1_evidence::BalanceDiff>, ReconstructionError> {
        self.fetch_prestate_diff_inner(tx_hash).await.map(Some)
    }
}

fn raw_log_from_rpc(log: RpcLog) -> Result<RawLog, ReconstructionError> {
    Ok(RawLog {
        address: parse_address(&log.address)?,
        topics: log
            .topics
            .iter()
            .map(|topic| parse_b256(topic).map(|topic| *topic))
            .collect::<Result<Vec<_>, _>>()?,
        data: parse_hex_bytes(&log.data)?,
        log_index: log
            .log_index
            .as_deref()
            .map(parse_u32_hex)
            .transpose()?
            .unwrap_or(0),
    })
}

fn parse_address(value: &str) -> Result<Address, ReconstructionError> {
    let bytes = parse_hex_bytes(value)?;
    if bytes.len() != 20 {
        return Err(ReconstructionError::Provider(format!(
            "expected 20-byte address, got {} bytes",
            bytes.len()
        )));
    }
    Ok(Address::from_slice(&bytes))
}

fn parse_b256(value: &str) -> Result<B256, ReconstructionError> {
    let bytes = parse_hex_bytes(value)?;
    if bytes.len() != 32 {
        return Err(ReconstructionError::Provider(format!(
            "expected 32-byte value, got {} bytes",
            bytes.len()
        )));
    }
    Ok(B256::from_slice(&bytes))
}

fn parse_u256_hex(value: &str) -> Result<U256, ReconstructionError> {
    let bytes = parse_hex_bytes(value)?;
    Ok(U256::from_be_slice(if bytes.len() > 32 {
        &bytes[bytes.len() - 32..]
    } else {
        &bytes
    }))
}

fn parse_u64_hex(value: &str) -> Result<u64, ReconstructionError> {
    let raw = strip_0x(value);
    u64::from_str_radix(if raw.is_empty() { "0" } else { raw }, 16)
        .map_err(|err| ReconstructionError::Provider(format!("invalid u64 hex `{value}`: {err}")))
}

fn parse_u32_hex(value: &str) -> Result<u32, ReconstructionError> {
    let raw = parse_u64_hex(value)?;
    Ok(raw.min(u32::MAX as u64) as u32)
}

fn parse_u8_hex(value: &str) -> Result<u8, ReconstructionError> {
    let raw = parse_u64_hex(value)?;
    Ok(raw.min(u8::MAX as u64) as u8)
}

fn parse_hex_bytes(value: &str) -> Result<Vec<u8>, ReconstructionError> {
    let raw = strip_0x(value);
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    hex::decode(if raw.len() % 2 == 0 {
        raw.to_string()
    } else {
        format!("0{raw}")
    })
    .map_err(|err| ReconstructionError::Provider(format!("invalid hex `{value}`: {err}")))
}

fn strip_0x(value: &str) -> &str {
    value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value)
}
