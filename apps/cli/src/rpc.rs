//! Minimal JSON-RPC client for the reads the CLI needs.
//!
//! Endpoint URLs usually embed an API key, so no error from here ever
//! includes the URL.

use alloy_primitives::{Address, B256};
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
            // A hung connection must fail, so callers can retry elsewhere.
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .build()
                .unwrap_or_default(),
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

    /// Raw logs with `topic0` in `from..=to`, as the node returned them.
    pub async fn transfer_logs(&self, from: u64, to: u64, topic0: &str) -> Result<Vec<Value>> {
        let filter = json!([{
            "fromBlock": format!("{from:#x}"), "toBlock": format!("{to:#x}"), "topics": [topic0],
        }]);
        match self.call("eth_getLogs", filter).await? {
            Value::Array(logs) => Ok(logs),
            _ => bail!("eth_getLogs: result is not an array"),
        }
    }

    /// A block's timestamp, and whether its bloom filter says it has any logs.
    pub async fn block_header(&self, block: u64) -> Result<(u64, bool)> {
        let header = self
            .call(
                "eth_getBlockByNumber",
                json!([format!("{block:#x}"), false]),
            )
            .await?;
        let time = header["timestamp"]
            .as_str()
            .with_context(|| format!("block {block}: not available yet"))?;
        let bloom = header["logsBloom"].as_str().unwrap_or("0x");
        Ok((
            u64::from_str_radix(time.trim_start_matches("0x"), 16).context("bad timestamp")?,
            bloom.trim_start_matches("0x").bytes().any(|b| b != b'0'),
        ))
    }

    /// Runtime code size of each address at the head, in one call.
    ///
    /// The call runs a small init program that loops over the addresses
    /// appended to it and returns `extcodesize` for each.
    pub async fn code_sizes(&self, addresses: &[Address]) -> Result<Vec<u64>> {
        const PROGRAM: &str =
            "602960205b813814602157601482600c395f513b815260200190601401906004565b602090036020f3";
        let mut data = format!("0x{PROGRAM}");
        for address in addresses {
            data.push_str(&hex::encode(address));
        }
        let text = self
            .call_str("eth_call", json!([{ "data": data }, "latest"]))
            .await?;
        let bytes = hex::decode(text.trim_start_matches("0x")).context("eth_call: not hex")?;
        if bytes.len() != addresses.len() * 32 {
            bail!("eth_call: expected {} code sizes", addresses.len());
        }
        Ok(bytes
            .as_chunks::<32>()
            .0
            .iter()
            .map(|word| word[24..].iter().fold(0, |n, b| n << 8 | u64::from(*b)))
            .collect())
    }

    /// Who signed a transaction and what it called.
    pub async fn sender_and_target(&self, tx: B256) -> Result<(Address, Option<Address>)> {
        let found = self.call("eth_getTransactionByHash", json!([tx])).await?;
        let from = found["from"].as_str().context("transaction not found")?;
        let to = found["to"].as_str().map(str::parse).transpose()?;
        Ok((from.parse()?, to))
    }

    pub async fn code_at(&self, address: Address, block: u64) -> Result<Vec<u8>> {
        let text = self
            .call_str("eth_getCode", json!([address, format!("{block:#x}")]))
            .await?;
        paralens_bytecode::parse_hex(&text).context("eth_getCode: not hex")
    }
}
