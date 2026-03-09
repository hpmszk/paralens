//! Thin JSON-RPC wrapper: `eth_call` at block and `eth_getBlockByNumber` for timestamp.

use super::PriceError;
use std::sync::Arc;

/// Minimal Ethereum JSON-RPC client backed by `reqwest`.
#[derive(Clone)]
pub struct RpcClient {
    client: reqwest::Client,
    url: Arc<String>,
}

impl RpcClient {
    pub fn new(url: &str) -> Self {
        Self {
            client: reqwest::Client::new(),
            url: Arc::new(url.to_string()),
        }
    }

    /// Execute `eth_call` against `to` with `data` at `block_number`.
    /// Returns raw hex-decoded bytes of the return value.
    pub async fn eth_call(
        &self,
        to: alloy_primitives::Address,
        data: &[u8],
        block_number: u64,
    ) -> Result<Vec<u8>, PriceError> {
        let block_hex = format!("0x{:x}", block_number);
        let data_hex = format!("0x{}", hex::encode(data));
        let to_hex = format!("0x{}", hex::encode(to.as_slice()));

        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "eth_call",
            "params": [
                { "to": to_hex, "data": data_hex },
                block_hex
            ]
        });

        let http_resp = self
            .client
            .post(self.url.as_str())
            .json(&body)
            .send()
            .await
            .map_err(|e| PriceError::Rpc(format!("HTTP request failed: {e}")))?;

        let status = http_resp.status();
        let raw_body = http_resp
            .text()
            .await
            .map_err(|e| PriceError::Rpc(format!("failed to read response: {e}")))?;

        if !status.is_success() {
            return Err(PriceError::Rpc(format!(
                "HTTP {status}: {}",
                &raw_body[..raw_body.len().min(200)]
            )));
        }

        let resp: serde_json::Value = serde_json::from_str(&raw_body).map_err(|e| {
            PriceError::Rpc(format!(
                "invalid JSON from RPC ({}): {}",
                e,
                &raw_body[..raw_body.len().min(200)]
            ))
        })?;

        if let Some(err) = resp.get("error") {
            return Err(PriceError::Rpc(format!("{}", err)));
        }

        let result_str = resp["result"]
            .as_str()
            .ok_or_else(|| PriceError::Rpc("missing result field".into()))?;

        let trimmed = result_str.strip_prefix("0x").unwrap_or(result_str);
        hex::decode(trimmed).map_err(|e| PriceError::Rpc(e.to_string()))
    }

    /// Fetch block timestamp via `eth_getBlockByNumber` (no full tx objects).
    pub async fn block_timestamp(&self, block_number: u64) -> Result<u64, PriceError> {
        let block_hex = format!("0x{:x}", block_number);
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "eth_getBlockByNumber",
            "params": [block_hex, false]
        });

        let http_resp = self
            .client
            .post(self.url.as_str())
            .json(&body)
            .send()
            .await
            .map_err(|e| PriceError::Rpc(format!("HTTP request failed: {e}")))?;

        let status = http_resp.status();
        let raw_body = http_resp
            .text()
            .await
            .map_err(|e| PriceError::Rpc(format!("failed to read response: {e}")))?;

        if !status.is_success() {
            return Err(PriceError::Rpc(format!(
                "HTTP {status}: {}",
                &raw_body[..raw_body.len().min(200)]
            )));
        }

        let resp: serde_json::Value = serde_json::from_str(&raw_body).map_err(|e| {
            PriceError::Rpc(format!(
                "invalid JSON from RPC ({}): {}",
                e,
                &raw_body[..raw_body.len().min(200)]
            ))
        })?;

        if let Some(err) = resp.get("error") {
            return Err(PriceError::Rpc(format!("{}", err)));
        }

        let ts_hex = resp["result"]["timestamp"]
            .as_str()
            .ok_or_else(|| PriceError::Rpc("missing block timestamp".into()))?;

        let trimmed = ts_hex.strip_prefix("0x").unwrap_or(ts_hex);
        u64::from_str_radix(trimmed, 16).map_err(|e| PriceError::Rpc(e.to_string()))
    }
}
