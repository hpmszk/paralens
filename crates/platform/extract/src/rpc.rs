//! JSON-RPC source.
//!
//! Per block: `eth_getBlockByNumber` (full transactions), `eth_getBlockReceipts`
//! for status, gas and logs, and `trace_block` when the endpoint traces. Logs
//! come from receipts, never from ranged `eth_getLogs`, which hosted endpoints
//! cap (`docs/architecture/research-notes.md`). Without tracing, `contracts`
//! holds top-level deployments with code from `eth_getCode` at that block.

use std::time::Duration;

use alloy_primitives::{Address, Bytes, B256, U256, U64};
use async_trait::async_trait;
use futures::{StreamExt, TryStreamExt};
use paralens_facts::{
    Block, BlockRange, CallType, Contract, Coverage, FactBatch, Log, Table, Trace, TraceKind,
    Transaction,
};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::derive::contracts_from_traces;
use crate::source::{with_retry, Heads, Source, SourceError};

/// A minimal JSON-RPC client. Errors never include the URL, which embeds keys.
#[derive(Clone)]
pub struct JsonRpc {
    http: reqwest::Client,
    url: String,
}

impl std::fmt::Debug for JsonRpc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JsonRpc(<redacted url>)")
    }
}

impl JsonRpc {
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .expect("static client configuration"),
            url: url.into(),
        }
    }

    /// Call `method`, deserializing `result` (which may be JSON `null`).
    ///
    /// # Errors
    /// HTTP failures and JSON-RPC errors map to [`SourceError`]; "method not
    /// found" (-32601) and HTTP 400/404/405 become [`SourceError::Unsupported`].
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, SourceError> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let resp = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|e| SourceError::Transport(format!("{method}: {}", e.without_url())))?;
        let status = resp.status();
        if status.as_u16() == 429 {
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            return Err(SourceError::RateLimited {
                message: format!("{method}: HTTP 429"),
                retry_after,
            });
        }
        if matches!(status.as_u16(), 400 | 404 | 405) {
            return Err(SourceError::Unsupported(format!("{method}: HTTP {status}")));
        }
        if !status.is_success() {
            return Err(SourceError::Transport(format!("{method}: HTTP {status}")));
        }
        let mut value: Value = resp
            .json()
            .await
            .map_err(|e| SourceError::Transport(format!("{method}: {}", e.without_url())))?;
        if let Some(err) = value.get("error") {
            let code = err.get("code").and_then(Value::as_i64).unwrap_or(0);
            let message = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(if code == -32601 {
                SourceError::Unsupported(format!("{method}: {message}"))
            } else {
                SourceError::Transport(format!("{method}: {code} {message}"))
            });
        }
        let result = value
            .get_mut("result")
            .map(Value::take)
            .unwrap_or(Value::Null);
        serde_json::from_value(result)
            .map_err(|e| SourceError::Invalid(format!("{method}: unexpected result: {e}")))
    }

    /// `eth_chainId`.
    ///
    /// # Errors
    /// Returns an error when the call fails or the id is malformed.
    pub async fn chain_id(&self) -> Result<u64, SourceError> {
        let hex: String = self.call("eth_chainId", json!([])).await?;
        paralens_verify::chain::parse_chain_id_hex(&hex).map_err(SourceError::Invalid)
    }

    /// Latest and finalized block numbers.
    ///
    /// # Errors
    /// Returns an error when either tag is unavailable.
    pub async fn heads(&self) -> Result<Heads, SourceError> {
        let latest: Option<HeaderOnly> = self
            .call("eth_getBlockByNumber", json!(["latest", false]))
            .await?;
        let finalized: Option<HeaderOnly> = self
            .call("eth_getBlockByNumber", json!(["finalized", false]))
            .await?;
        match (latest, finalized) {
            (Some(l), Some(f)) => Ok(Heads {
                latest: l.number.to(),
                finalized: f.number.to(),
            }),
            _ => Err(SourceError::Unsupported(
                "endpoint does not report the latest and finalized blocks".into(),
            )),
        }
    }

    /// Hash of block `number`, if the endpoint has it.
    ///
    /// # Errors
    /// Returns an error when the call fails.
    pub async fn block_hash(&self, number: u64) -> Result<Option<B256>, SourceError> {
        let header: Option<HeaderOnly> = self
            .call("eth_getBlockByNumber", json!([hex(number), false]))
            .await?;
        Ok(header.map(|h| h.hash))
    }

    /// Timestamp of block `number`.
    ///
    /// # Errors
    /// Returns an error when the block is unavailable.
    pub async fn block_timestamp(&self, number: u64) -> Result<u64, SourceError> {
        let header: Option<HeaderOnly> = self
            .call("eth_getBlockByNumber", json!([hex(number), false]))
            .await?;
        header
            .map(|h| h.timestamp.to())
            .ok_or_else(|| SourceError::Transport(format!("block {number} not available")))
    }

    /// Runtime code of `address` at the end of block `number`.
    ///
    /// # Errors
    /// Returns an error when the call fails.
    pub async fn code_at(&self, address: Address, number: u64) -> Result<Bytes, SourceError> {
        self.call("eth_getCode", json!([address, hex(number)]))
            .await
    }
}

fn hex(n: u64) -> String {
    format!("0x{n:x}")
}

#[derive(Deserialize)]
struct HeaderOnly {
    number: U64,
    hash: B256,
    timestamp: U64,
}

// ---- wire shapes ------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcBlock {
    pub number: U64,
    pub hash: B256,
    pub parent_hash: B256,
    pub timestamp: U64,
    pub miner: Address,
    pub gas_used: U64,
    pub gas_limit: U64,
    #[serde(default)]
    pub base_fee_per_gas: Option<U256>,
    pub transactions: Vec<RpcTx>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcTx {
    pub hash: B256,
    pub from: Address,
    #[serde(default)]
    pub to: Option<Address>,
    pub value: U256,
    pub input: Bytes,
    pub nonce: U64,
    pub gas: U64,
    #[serde(default)]
    pub gas_price: Option<U256>,
    #[serde(default, rename = "type")]
    pub tx_type: Option<U64>,
    pub transaction_index: U64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcReceipt {
    pub transaction_hash: B256,
    pub transaction_index: U64,
    pub block_hash: B256,
    #[serde(default)]
    pub status: Option<U64>,
    pub gas_used: U64,
    #[serde(default)]
    pub effective_gas_price: Option<U256>,
    #[serde(default)]
    pub contract_address: Option<Address>,
    pub logs: Vec<RpcLog>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcLog {
    pub address: Address,
    pub topics: Vec<B256>,
    pub data: Bytes,
    pub log_index: U64,
    pub transaction_index: U64,
    pub transaction_hash: B256,
    pub block_hash: B256,
    #[serde(default)]
    pub removed: bool,
}

/// One entry of `trace_block` (Parity/OpenEthereum format, also served by Reth and Erigon).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParityTrace {
    pub action: ParityAction,
    #[serde(default)]
    pub result: Option<ParityResult>,
    pub subtraces: u64,
    pub trace_address: Vec<u64>,
    #[serde(default)]
    pub transaction_hash: Option<B256>,
    #[serde(default)]
    pub transaction_position: Option<u64>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub error: Option<String>,
    pub block_hash: B256,
    pub block_number: u64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParityAction {
    #[serde(default)]
    pub call_type: Option<String>,
    #[serde(default)]
    pub from: Option<Address>,
    #[serde(default)]
    pub to: Option<Address>,
    #[serde(default)]
    pub value: Option<U256>,
    #[serde(default)]
    pub input: Option<Bytes>,
    #[serde(default)]
    pub init: Option<Bytes>,
    #[serde(default)]
    pub address: Option<Address>,
    #[serde(default)]
    pub refund_address: Option<Address>,
    #[serde(default)]
    pub balance: Option<U256>,
    #[serde(default)]
    pub author: Option<Address>,
    #[serde(default)]
    pub creation_method: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParityResult {
    #[serde(default)]
    pub gas_used: Option<U64>,
    #[serde(default)]
    pub output: Option<Bytes>,
    #[serde(default)]
    pub address: Option<Address>,
    #[serde(default)]
    pub code: Option<Bytes>,
}

fn small(v: U64, what: &str) -> Result<u32, SourceError> {
    u32::try_from(v.to::<u64>())
        .map_err(|_| SourceError::Invalid(format!("{what} {v} out of range")))
}

/// Convert one block's RPC responses into facts.
///
/// `traces` is `Some` when the endpoint traces; then `contracts` is derived
/// from them. Otherwise the returned batch has no contracts yet and the
/// second value lists top-level deployments whose code must be fetched.
///
/// # Errors
/// Returns [`SourceError::Inconsistent`] when the responses describe
/// different blocks (a reorg between calls), and [`SourceError::Invalid`] on
/// malformed data.
pub fn convert_block(
    block: RpcBlock,
    receipts: Vec<RpcReceipt>,
    traces: Option<Vec<ParityTrace>>,
) -> Result<(FactBatch, Vec<(Transaction, Address)>), SourceError> {
    let number: u64 = block.number.to();
    let hash = block.hash;
    let range = BlockRange::new(number, number + 1);
    let coverage = Coverage {
        traces: traces.is_some(),
    };
    let mut batch = FactBatch::new(range, &Table::ALL, coverage);
    if receipts.len() != block.transactions.len() {
        return Err(SourceError::Inconsistent(format!(
            "block {number} has {} transactions but {} receipts",
            block.transactions.len(),
            receipts.len()
        )));
    }
    batch.blocks.push(Block {
        block_number: number,
        block_hash: hash,
        parent_hash: block.parent_hash,
        timestamp: block.timestamp.to(),
        miner: block.miner,
        gas_used: block.gas_used.to(),
        gas_limit: block.gas_limit.to(),
        base_fee_per_gas: block.base_fee_per_gas,
        tx_count: u32::try_from(block.transactions.len())
            .map_err(|_| SourceError::Invalid("too many transactions".into()))?,
    });
    let mut deployments = Vec::new();
    for (tx, receipt) in block.transactions.into_iter().zip(receipts) {
        if receipt.transaction_hash != tx.hash || receipt.block_hash != hash {
            return Err(SourceError::Inconsistent(format!(
                "receipt for {} does not match block {number} ({hash})",
                receipt.transaction_hash
            )));
        }
        let status = receipt.status.map(|s| s == U64::from(1));
        let row = Transaction {
            block_number: number,
            block_hash: hash,
            tx_index: small(tx.transaction_index, "transaction index")?,
            tx_hash: tx.hash,
            from: tx.from,
            to: tx.to,
            value: tx.value,
            input: tx.input,
            nonce: tx.nonce.to(),
            gas_limit: tx.gas.to(),
            gas_price: receipt.effective_gas_price.or(tx.gas_price),
            tx_type: tx.tx_type.map_or(Ok(0), |t| small(t, "transaction type"))?,
            status,
            gas_used: Some(receipt.gas_used.to()),
            contract_address: receipt.contract_address,
        };
        for log in receipt.logs {
            if log.removed || log.block_hash != hash {
                return Err(SourceError::Inconsistent(format!(
                    "log {} of block {number} was removed or is from another block",
                    log.log_index
                )));
            }
            let t = |i: usize| log.topics.get(i).copied();
            batch.logs.push(Log {
                block_number: number,
                block_hash: hash,
                tx_index: small(log.transaction_index, "log transaction index")?,
                tx_hash: log.transaction_hash,
                log_index: small(log.log_index, "log index")?,
                address: log.address,
                topic0: t(0),
                topic1: t(1),
                topic2: t(2),
                topic3: t(3),
                data: log.data,
            });
        }
        if let (Some(created), None) = (row.contract_address, &traces) {
            if status != Some(false) {
                deployments.push((row.clone(), created));
            }
        }
        batch.transactions.push(row);
    }
    if let Some(traces) = traces {
        for t in traces {
            if t.block_hash != hash || t.block_number != number {
                return Err(SourceError::Inconsistent(format!(
                    "trace from block {} ({}) in block {number}",
                    t.block_number, t.block_hash
                )));
            }
            batch.traces.push(convert_trace(t)?);
        }
        batch.contracts = contracts_from_traces(&batch.transactions, &batch.traces);
    }
    batch.normalize();
    Ok((batch, deployments))
}

/// Convert one Parity trace.
///
/// # Errors
/// Returns [`SourceError::Invalid`] on an unknown trace type.
pub fn convert_trace(t: ParityTrace) -> Result<Trace, SourceError> {
    let kind = TraceKind::parse(&t.kind)
        .ok_or_else(|| SourceError::Invalid(format!("unknown trace type {:?}", t.kind)))?;
    let a = t.action;
    let r = t.result.unwrap_or_default();
    let (call_type, from, to, value, input, output) = match kind {
        TraceKind::Call => (
            a.call_type.as_deref().and_then(CallType::parse),
            a.from,
            a.to,
            a.value,
            a.input,
            r.output,
        ),
        TraceKind::Create => (
            match a.creation_method.as_deref() {
                Some("create2") => Some(CallType::Create2),
                _ => Some(CallType::Create),
            },
            a.from,
            r.address,
            a.value,
            a.init,
            r.code,
        ),
        TraceKind::Selfdestruct => (None, a.address, a.refund_address, a.balance, None, None),
        TraceKind::Reward => (None, None, a.author, a.value, None, None),
    };
    let to_u32 = |v: u64| {
        u32::try_from(v).map_err(|_| SourceError::Invalid("trace index out of range".into()))
    };
    Ok(Trace {
        block_number: t.block_number,
        block_hash: t.block_hash,
        tx_index: t.transaction_position.map(to_u32).transpose()?,
        tx_hash: t.transaction_hash,
        trace_address: t
            .trace_address
            .into_iter()
            .map(to_u32)
            .collect::<Result<_, _>>()?,
        subtraces: to_u32(t.subtraces)?,
        kind,
        call_type,
        from,
        to,
        value: value.unwrap_or_default(),
        input,
        output,
        gas_used: r.gas_used.map(|g| g.to()),
        error: t.error,
    })
}

/// How to treat tracing on an RPC endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceMode {
    /// Probe `trace_block` once and use it if it works.
    Auto,
    /// Fail if the endpoint does not trace.
    Required,
    /// Never trace.
    Off,
}

/// The JSON-RPC source.
#[derive(Debug, Clone)]
pub struct RpcSource {
    rpc: JsonRpc,
    traces: bool,
    concurrency: usize,
}

impl RpcSource {
    /// Connect, check the chain id against `declared` (I10), and decide on tracing.
    ///
    /// # Errors
    /// Returns an error on a chain mismatch, or when tracing is required and unavailable.
    pub async fn connect(
        url: &str,
        declared: u64,
        mode: TraceMode,
        concurrency: usize,
    ) -> Result<Self, SourceError> {
        let rpc = JsonRpc::new(url);
        let reported = rpc.chain_id().await?;
        paralens_verify::chain::check_reported_chain(declared, reported)
            .map_err(|e| SourceError::Invalid(e.to_string()))?;
        let traces = match mode {
            TraceMode::Off => false,
            TraceMode::Auto | TraceMode::Required => {
                let heads = rpc.heads().await?;
                let probe: Result<Value, _> =
                    rpc.call("trace_block", json!([hex(heads.finalized)])).await;
                match (probe, mode) {
                    (Ok(Value::Array(_)), _) => true,
                    (Ok(_) | Err(_), TraceMode::Required) => {
                        return Err(SourceError::Unsupported(
                            "endpoint does not serve trace_block".into(),
                        ))
                    }
                    _ => false,
                }
            }
        };
        Ok(Self {
            rpc,
            traces,
            concurrency: concurrency.max(1),
        })
    }

    #[must_use]
    pub fn client(&self) -> &JsonRpc {
        &self.rpc
    }

    async fn fetch_block(&self, number: u64) -> Result<FactBatch, SourceError> {
        let block: Option<RpcBlock> = self
            .rpc
            .call("eth_getBlockByNumber", json!([hex(number), true]))
            .await?;
        let block = block
            .ok_or_else(|| SourceError::Transport(format!("block {number} not available yet")))?;
        let receipts: Option<Vec<RpcReceipt>> = self
            .rpc
            .call("eth_getBlockReceipts", json!([hex(number)]))
            .await?;
        let receipts = receipts.ok_or_else(|| {
            SourceError::Transport(format!("receipts of {number} not available yet"))
        })?;
        let traces = if self.traces {
            let t: Option<Vec<ParityTrace>> =
                self.rpc.call("trace_block", json!([hex(number)])).await?;
            Some(t.ok_or_else(|| {
                SourceError::Transport(format!("traces of {number} not available yet"))
            })?)
        } else {
            None
        };
        let (mut batch, deployments) = convert_block(block, receipts, traces)?;
        for (tx, address) in deployments {
            let code = self.rpc.code_at(address, number).await?;
            batch.contracts.push(Contract::new(
                number,
                tx.block_hash,
                tx.tx_index,
                tx.tx_hash,
                Vec::new(),
                address,
                tx.from,
                tx.from,
                code,
                Some(&tx.input),
            ));
        }
        batch.normalize();
        Ok(batch)
    }
}

#[async_trait]
impl Source for RpcSource {
    fn name(&self) -> String {
        if self.traces {
            "rpc+trace".into()
        } else {
            "rpc".into()
        }
    }

    fn tables(&self) -> Vec<Table> {
        Table::ALL.to_vec()
    }

    fn coverage(&self) -> Coverage {
        Coverage {
            traces: self.traces,
        }
    }

    async fn chain_id(&self) -> Result<u64, SourceError> {
        self.rpc.chain_id().await
    }

    async fn heads(&self) -> Result<Heads, SourceError> {
        self.rpc.heads().await
    }

    async fn block_hash(&self, number: u64) -> Result<Option<B256>, SourceError> {
        self.rpc.block_hash(number).await
    }

    async fn fetch(&self, range: BlockRange) -> Result<FactBatch, SourceError> {
        let per_block: Vec<FactBatch> = futures::stream::iter(range.start..range.end)
            .map(|n| with_retry(5, Duration::from_millis(250), move || self.fetch_block(n)))
            .buffered(self.concurrency)
            .try_collect()
            .await?;
        let mut out = FactBatch::new(range, &Table::ALL, self.coverage());
        out.range = None;
        for b in per_block {
            out.extend(b);
        }
        out.range = Some(range);
        out.normalize();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = r#"{
      "number": "0x10", "hash": "0x1111111111111111111111111111111111111111111111111111111111111111",
      "parentHash": "0x0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f",
      "timestamp": "0x6553f100", "miner": "0x95222290dd7278aa3ddd389cc1e1d165cc4bafe5",
      "gasUsed": "0xa410", "gasLimit": "0x1c9c380", "baseFeePerGas": "0x7",
      "transactions": [
        {"hash": "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
         "from": "0x00000000000000000000000000000000000000f1", "to": null, "value": "0x0",
         "input": "0x6080", "nonce": "0x3", "gas": "0x30000", "gasPrice": "0x9", "type": "0x2",
         "transactionIndex": "0x0", "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111"},
        {"hash": "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
         "from": "0x00000000000000000000000000000000000000f2", "to": "0x00000000000000000000000000000000000000c1",
         "value": "0xde0b6b3a7640000", "input": "0xa9059cbb", "nonce": "0x0", "gas": "0x5208",
         "transactionIndex": "0x1"}
      ]
    }"#;

    const RECEIPTS: &str = r#"[
      {"transactionHash": "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "transactionIndex": "0x0",
       "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111", "status": "0x1",
       "gasUsed": "0x5208", "effectiveGasPrice": "0x8",
       "contractAddress": "0x00000000000000000000000000000000000000c1", "logs": []},
      {"transactionHash": "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "transactionIndex": "0x1",
       "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111", "status": "0x0",
       "gasUsed": "0x5208", "contractAddress": null,
       "logs": [{"address": "0x00000000000000000000000000000000000000c1",
                 "topics": ["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef"],
                 "data": "0x", "logIndex": "0x0", "transactionIndex": "0x1",
                 "transactionHash": "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                 "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111",
                 "blockNumber": "0x10", "removed": false}]}
    ]"#;

    const TRACES: &str = r#"[
      {"action": {"from": "0x00000000000000000000000000000000000000f1", "value": "0x0", "gas": "0x30000",
                  "init": "0x6080", "creationMethod": "create"},
       "result": {"gasUsed": "0x100", "address": "0x00000000000000000000000000000000000000c1", "code": "0x6001"},
       "subtraces": 0, "traceAddress": [], "transactionHash": "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
       "transactionPosition": 0, "type": "create",
       "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111", "blockNumber": 16},
      {"action": {"callType": "call", "from": "0x00000000000000000000000000000000000000f2",
                  "to": "0x00000000000000000000000000000000000000c1", "value": "0xde0b6b3a7640000",
                  "gas": "0x5208", "input": "0xa9059cbb"},
       "error": "Reverted",
       "subtraces": 0, "traceAddress": [], "transactionHash": "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
       "transactionPosition": 1, "type": "call",
       "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111", "blockNumber": 16},
      {"action": {"author": "0x95222290dd7278aa3ddd389cc1e1d165cc4bafe5", "value": "0x1bc16d674ec80000", "rewardType": "block"},
       "subtraces": 0, "traceAddress": [], "type": "reward",
       "blockHash": "0x1111111111111111111111111111111111111111111111111111111111111111", "blockNumber": 16}
    ]"#;

    fn parts() -> (RpcBlock, Vec<RpcReceipt>) {
        (
            serde_json::from_str(BLOCK).unwrap(),
            serde_json::from_str(RECEIPTS).unwrap(),
        )
    }

    #[test]
    fn converts_a_block_without_traces() {
        let (block, receipts) = parts();
        let (batch, deployments) = convert_block(block, receipts, None).unwrap();
        paralens_facts::validate(&batch).unwrap();
        assert_eq!(batch.blocks[0].tx_count, 2);
        assert_eq!(
            batch.transactions[0].gas_price,
            Some(U256::from(8)),
            "effective price wins"
        );
        assert_eq!(batch.transactions[1].gas_price, None);
        assert_eq!(batch.transactions[1].status, Some(false));
        assert_eq!(batch.transactions[1].tx_type, 0, "absent type is legacy");
        assert_eq!(batch.logs.len(), 1);
        assert!(!batch.coverage.traces && batch.traces.is_empty());
        assert_eq!(
            deployments.len(),
            1,
            "one successful top-level deployment needs code"
        );
        assert_eq!(deployments[0].1, Address::with_last_byte(0xc1));
    }

    #[test]
    fn converts_a_block_with_traces() {
        let (block, receipts) = parts();
        let traces: Vec<ParityTrace> = serde_json::from_str(TRACES).unwrap();
        let (batch, deployments) = convert_block(block, receipts, Some(traces)).unwrap();
        paralens_facts::validate(&batch).unwrap();
        assert!(
            deployments.is_empty(),
            "traces supply contracts and their code"
        );
        assert_eq!(batch.traces.len(), 3);
        let create = batch
            .traces
            .iter()
            .find(|t| t.kind == TraceKind::Create)
            .unwrap();
        assert_eq!(create.to, Some(Address::with_last_byte(0xc1)));
        assert_eq!(
            create.output.as_ref().map(|b| b.to_vec()),
            Some(vec![0x60, 0x01])
        );
        let reward = batch
            .traces
            .iter()
            .find(|t| t.kind == TraceKind::Reward)
            .unwrap();
        assert_eq!(reward.tx_index, None);
        assert_eq!(batch.contracts.len(), 1);
        assert_eq!(batch.contracts[0].code.as_ref(), &[0x60, 0x01]);
        assert_eq!(batch.contracts[0].deployer, Address::with_last_byte(0xf1));
    }

    #[test]
    fn mismatched_receipts_are_a_race_not_data() {
        let (block, mut receipts) = parts();
        receipts[0].block_hash = B256::ZERO;
        let err = convert_block(block, receipts, None).unwrap_err();
        assert!(matches!(err, SourceError::Inconsistent(_)) && err.retryable());

        let (block, mut receipts) = parts();
        receipts.pop();
        assert!(matches!(
            convert_block(block, receipts, None),
            Err(SourceError::Inconsistent(_))
        ));
    }
}
