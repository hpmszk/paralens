//! Raw JSON-RPC request/response records on disk.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::key;
use super::DataStore;
use super::SCHEMA_VERSION;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRecord {
    pub schema_version: u32,
    pub provider: String,
    pub method: String,
    pub params: Value,
    pub request: Value,
    /// Full JSON-RPC HTTP body returned by the node (parsed).
    pub response: Value,
    pub fetched_at_ms: u64,
}

impl RpcRecord {
    pub fn new(
        provider: impl Into<String>,
        method: impl Into<String>,
        params: Value,
        request: Value,
        response: Value,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            provider: provider.into(),
            method: method.into(),
            params,
            request,
            response,
            fetched_at_ms: unix_ms_now(),
        }
    }
}

impl DataStore {
    pub fn rpc_request_id(&self, method: &str, params: &Value) -> String {
        key::rpc_request_id(&self.endpoint_id, method, params)
    }

    pub fn rpc_record_key(&self, request_id: &str) -> String {
        format!(
            "chainnodes/{}/{}/rpc/{request_id}.json",
            self.chain_segment, self.endpoint_id
        )
    }

    pub async fn load_rpc_record(&self, request_id: &str) -> std::io::Result<Option<RpcRecord>> {
        if self.refresh_chainnodes {
            return Ok(None);
        }
        let key = self.rpc_record_key(request_id);
        let Some(bytes) = self.blob().get(&key).await? else {
            return Ok(None);
        };
        let record: RpcRecord = serde_json::from_slice(&bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode {key}: {err}"),
            )
        })?;
        Ok(Some(record))
    }

    pub async fn store_rpc_record(
        &self,
        request_id: &str,
        record: &RpcRecord,
    ) -> std::io::Result<()> {
        write_json_blob(self, &self.rpc_record_key(request_id), record).await
    }

    pub async fn load_rpc_response_value(
        &self,
        method: &str,
        params: &Value,
    ) -> std::io::Result<Option<Value>> {
        let request_id = self.rpc_request_id(method, params);
        Ok(self
            .load_rpc_record(&request_id)
            .await?
            .map(|record| record.response))
    }

    pub async fn store_rpc_exchange(
        &self,
        provider: &str,
        method: &str,
        params: &Value,
        request: &Value,
        response_bytes: &[u8],
    ) -> std::io::Result<()> {
        let response: Value = serde_json::from_slice(response_bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("rpc response is not JSON for {method}: {err}"),
            )
        })?;
        let request_id = self.rpc_request_id(method, params);
        let record = RpcRecord::new(provider, method, params.clone(), request.clone(), response);
        self.store_rpc_record(&request_id, &record).await
    }

    pub fn trace_record_key(&self, tx_hash: alloy_primitives::B256) -> String {
        format!(
            "chainnodes/{}/{}/trace/{}.json",
            self.chain_segment,
            self.endpoint_id,
            key::trace_file_name(tx_hash)
        )
    }

    pub async fn load_trace_response_bytes(
        &self,
        tx_hash: alloy_primitives::B256,
        request: &Value,
    ) -> std::io::Result<Option<Vec<u8>>> {
        if self.refresh_chainnodes {
            return Ok(None);
        }
        let key = self.trace_record_key(tx_hash);
        let Some(bytes) = self.blob().get(&key).await? else {
            return Ok(None);
        };
        let record: RpcRecord = serde_json::from_slice(&bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode trace {key}: {err}"),
            )
        })?;
        if record.request != *request {
            return Ok(None);
        }
        serde_json::to_vec(&record.response)
            .map(Some)
            .map_err(Into::into)
    }

    pub fn prestate_record_key(&self, tx_hash: alloy_primitives::B256) -> String {
        format!(
            "chainnodes/{}/{}/trace/{}_prestate.json",
            self.chain_segment,
            self.endpoint_id,
            key::trace_file_name(tx_hash)
        )
    }

    pub async fn load_prestate_response_bytes(
        &self,
        tx_hash: alloy_primitives::B256,
        request: &Value,
    ) -> std::io::Result<Option<Vec<u8>>> {
        if self.refresh_chainnodes {
            return Ok(None);
        }
        let key = self.prestate_record_key(tx_hash);
        let Some(bytes) = self.blob().get(&key).await? else {
            return Ok(None);
        };
        let record: RpcRecord = serde_json::from_slice(&bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode prestate {key}: {err}"),
            )
        })?;
        if record.request != *request {
            return Ok(None);
        }
        serde_json::to_vec(&record.response)
            .map(Some)
            .map_err(Into::into)
    }

    pub async fn store_prestate_exchange(
        &self,
        provider: &str,
        tx_hash: alloy_primitives::B256,
        request: &Value,
        response_bytes: &[u8],
    ) -> std::io::Result<()> {
        let response: Value = serde_json::from_slice(response_bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("prestate response is not JSON for {tx_hash:#x}: {err}"),
            )
        })?;
        let record = RpcRecord::new(
            provider,
            "debug_traceTransaction_prestate",
            serde_json::json!([format!("{tx_hash:#x}")]),
            request.clone(),
            response,
        );
        write_json_blob(self, &self.prestate_record_key(tx_hash), &record).await
    }

    pub async fn store_trace_exchange(
        &self,
        provider: &str,
        tx_hash: alloy_primitives::B256,
        request: &Value,
        response_bytes: &[u8],
    ) -> std::io::Result<()> {
        let response: Value = serde_json::from_slice(response_bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("trace response is not JSON for {tx_hash:#x}: {err}"),
            )
        })?;
        let record = RpcRecord::new(
            provider,
            "debug_traceTransaction",
            serde_json::json!([format!("{tx_hash:#x}")]),
            request.clone(),
            response,
        );
        write_json_blob(self, &self.trace_record_key(tx_hash), &record).await
    }
}

async fn write_json_blob<T: Serialize + ?Sized>(
    store: &DataStore,
    key: &str,
    value: &T,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("encode {key}: {err}"),
        )
    })?;
    store.blob().put(key, bytes).await
}

fn unix_ms_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
