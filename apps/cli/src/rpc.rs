//! Minimal JSON-RPC client for the reads the CLI needs.
//!
//! Endpoint URLs usually embed an API key, so no error from here ever
//! includes the URL.

use alloy_primitives::Address;
use anyhow::{anyhow, bail, Context, Result};
use paralens_verify::chain::{check_reported_chain, parse_chain_id_hex};
use serde_json::{json, Value};

pub struct Client {
    http: reqwest::Client,
    url: String,
}

impl Client {
    pub fn new(url: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            url,
        }
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let response = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|e| anyhow!("{method}: {}", e.without_url()))?;
        let status = response.status();
        let reply: Value = response
            .json()
            .await
            .map_err(|e| anyhow!("{method}: HTTP {status}: {}", e.without_url()))?;
        if let Some(error) = reply.get("error") {
            bail!("{method}: {error}");
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| anyhow!("{method}: response has no result"))
    }

    async fn call_str(&self, method: &str, params: Value) -> Result<String> {
        let value = self.call(method, params).await?;
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("{method}: result is not a string"))
    }

    /// Invariant I10: a declared chain is checked against the one the endpoint
    /// reports before anything is read from it.
    pub async fn expect_chain(&self, declared: u64) -> Result<()> {
        let reported = parse_chain_id_hex(&self.call_str("eth_chainId", json!([])).await?)
            .map_err(|e| anyhow!("eth_chainId: {e}"))?;
        check_reported_chain(declared, reported).map_err(|e| anyhow!("{e}"))
    }

    pub async fn block_number(&self) -> Result<u64> {
        let text = self.call_str("eth_blockNumber", json!([])).await?;
        u64::from_str_radix(text.trim_start_matches("0x"), 16)
            .context("eth_blockNumber: not a hex number")
    }

    pub async fn code_at(&self, address: Address, block: u64) -> Result<Vec<u8>> {
        let text = self
            .call_str("eth_getCode", json!([address, format!("{block:#x}")]))
            .await?;
        paralens_bytecode::parse_hex(&text).context("eth_getCode: not hex")
    }
}
