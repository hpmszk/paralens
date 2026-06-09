//! Raw JSON-RPC request/response records on disk.

use std::path::Path;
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

    pub fn rpc_record_path(&self, request_id: &str) -> std::path::PathBuf {
        self.root
            .join("chainnodes")
            .join(&self.chain_segment)
            .join(&self.endpoint_id)
            .join("rpc")
            .join(format!("{request_id}.json"))
    }

    pub fn load_rpc_record(&self, request_id: &str) -> std::io::Result<Option<RpcRecord>> {
        if self.refresh_chainnodes {
            return Ok(None);
        }
        let path = self.rpc_record_path(request_id);
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path)?;
        let record: RpcRecord = serde_json::from_slice(&bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode {}: {err}", path.display()),
            )
        })?;
        Ok(Some(record))
    }

    pub fn store_rpc_record(&self, request_id: &str, record: &RpcRecord) -> std::io::Result<()> {
        let path = self.rpc_record_path(request_id);
        write_json_atomic(&path, record)
    }

    pub fn load_rpc_response_value(
        &self,
        method: &str,
        params: &Value,
    ) -> std::io::Result<Option<Value>> {
        let request_id = self.rpc_request_id(method, params);
        Ok(self
            .load_rpc_record(&request_id)?
            .map(|record| record.response))
    }

    pub fn store_rpc_exchange(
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
        self.store_rpc_record(&request_id, &record)
    }

    pub fn trace_record_path(&self, tx_hash: alloy_primitives::B256) -> std::path::PathBuf {
        self.root
            .join("chainnodes")
            .join(&self.chain_segment)
            .join(&self.endpoint_id)
            .join("trace")
            .join(format!("{}.json", key::trace_file_name(tx_hash)))
    }

    pub fn load_trace_response_bytes(
        &self,
        tx_hash: alloy_primitives::B256,
        request: &Value,
    ) -> std::io::Result<Option<Vec<u8>>> {
        if self.refresh_chainnodes {
            return Ok(None);
        }
        let path = self.trace_record_path(tx_hash);
        if !path.is_file() {
            return Ok(None);
        }
        let record: RpcRecord = serde_json::from_slice(&std::fs::read(&path)?).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode trace {}: {err}", path.display()),
            )
        })?;
        if record.request != *request {
            return Ok(None);
        }
        serde_json::to_vec(&record.response)
            .map(Some)
            .map_err(Into::into)
    }

    pub fn prestate_record_path(&self, tx_hash: alloy_primitives::B256) -> std::path::PathBuf {
        self.root
            .join("chainnodes")
            .join(&self.chain_segment)
            .join(&self.endpoint_id)
            .join("trace")
            .join(format!("{}_prestate.json", key::trace_file_name(tx_hash)))
    }

    pub fn load_prestate_response_bytes(
        &self,
        tx_hash: alloy_primitives::B256,
        request: &Value,
    ) -> std::io::Result<Option<Vec<u8>>> {
        if self.refresh_chainnodes {
            return Ok(None);
        }
        let path = self.prestate_record_path(tx_hash);
        if !path.is_file() {
            return Ok(None);
        }
        let record: RpcRecord = serde_json::from_slice(&std::fs::read(&path)?).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode prestate {}: {err}", path.display()),
            )
        })?;
        if record.request != *request {
            return Ok(None);
        }
        serde_json::to_vec(&record.response)
            .map(Some)
            .map_err(Into::into)
    }

    pub fn store_prestate_exchange(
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
        let path = self.prestate_record_path(tx_hash);
        let record = RpcRecord::new(
            provider,
            "debug_traceTransaction_prestate",
            serde_json::json!([format!("{tx_hash:#x}")]),
            request.clone(),
            response,
        );
        write_json_atomic(&path, &record)
    }

    pub fn store_trace_exchange(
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
        let path = self.trace_record_path(tx_hash);
        let record = RpcRecord::new(
            provider,
            "debug_traceTransaction",
            serde_json::json!([format!("{tx_hash:#x}")]),
            request.clone(),
            response,
        );
        write_json_atomic(&path, &record)
    }
}

fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(value).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("encode {}: {err}", path.display()),
        )
    })?;
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

fn unix_ms_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
