//! HyperSync → engine bridge: extract one transaction and convert to `RawTransaction`.

use alloy_primitives::{Address, B256, U256};
use async_trait::async_trait;
use hypersync_client::net_types::{
    block::BlockField, log::LogField, query::{JoinMode, Query}, trace::TraceField,
    transaction::TransactionField, TransactionFilter,
};
use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use hypersync_client::{Client, QueryResponse};

use crate::reconstruction::boundary::{
    raw_transaction_from_hypersync, BoundaryError, RawBlockMeta,
    RawTransaction as EngineRawTransaction,
};
use crate::reconstruction::error::ReconstructionError;
use crate::reconstruction::ingestion::{ChainId, ChainProvider};
use crate::reconstruction::trace_rpc::{GethTraceClient, NormalizedCallFrame, ProviderId, TraceRpc};

fn slice_addr(b: &[u8]) -> Option<Address> {
    if b.len() < 20 {
        return None;
    }
    Some(Address::from_slice(&b[b.len() - 20..]))
}

fn slice_u256_be(b: &[u8]) -> U256 {
    if b.is_empty() {
        return U256::ZERO;
    }
    let b = if b.len() > 32 { &b[b.len() - 32..] } else { b };
    U256::from_be_slice(b)
}

/// Normalize tx hash for comparison: lowercase, 0x prefix (string output paths only).
fn normalize_hash(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.starts_with("0x") {
        s
    } else {
        format!("0x{s}")
    }
}

/// Parse 32-byte tx hash for byte comparisons (no per-row `String` allocations).
fn want_hash_bytes(tx_hash: &str) -> Option<[u8; 32]> {
    let s = tx_hash.trim();
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    let bytes = hex::decode(s).ok()?;
    if bytes.len() != 32 {
        return None;
    }
    Some(bytes.try_into().ok()?)
}

fn hash_matches(h: &impl AsRef<[u8]>, want: &[u8; 32]) -> bool {
    h.as_ref() == want.as_slice()
}

/// Collect all transaction hashes from a wallet (or multi-tx) query response.
/// Use with `wallet_enrichment_query`; then for each hash call `bundle_from_response(response, &hash)`.
pub fn transaction_hashes_from_response(response: &QueryResponse) -> Vec<String> {
    response
        .data
        .transactions
        .iter()
        .flatten()
        .filter_map(|t| t.hash.as_ref().map(|h| normalize_hash(&h.to_string())))
        .collect()
}

/// Extract one transaction bundle from a HyperSync query response by transaction hash.
///
/// Flattens batched blocks/transactions/logs/traces, finds the matching transaction,
/// its block (by block_number), and all logs/traces with that transaction_hash.
/// Returns `None` if the transaction is not found or block is missing.
pub fn bundle_from_response(response: &QueryResponse, tx_hash: &str) -> Option<HypersyncTxBundle> {
    let want = want_hash_bytes(tx_hash)?;
    let blocks: Vec<Block> = response.data.blocks.iter().flatten().cloned().collect();
    let transactions: Vec<Transaction> = response
        .data
        .transactions
        .iter()
        .flatten()
        .cloned()
        .collect();
    let all_logs: Vec<Log> = response.data.logs.iter().flatten().cloned().collect();
    let all_traces: Vec<Trace> = response.data.traces.iter().flatten().cloned().collect();
    let tx = transactions
        .into_iter()
        .find(|t| t.hash.as_ref().map(|h| hash_matches(h, &want)).unwrap_or(false))?;
    let block_number = tx.block_number.as_ref().map(|n| u64::from(*n))?;
    let block = blocks
        .into_iter()
        .find(|b| b.number.as_ref().map(|n| u64::from(*n)) == Some(block_number))?;
    let logs: Vec<Log> = all_logs
        .into_iter()
        .filter(|l| {
            l.transaction_hash
                .as_ref()
                .map(|h| hash_matches(h, &want))
                .unwrap_or(false)
        })
        .collect();
    let traces: Vec<Trace> = all_traces
        .into_iter()
        .filter(|t| {
            t.transaction_hash
                .as_ref()
                .map(|h| hash_matches(h, &want))
                .unwrap_or(false)
        })
        .collect();
    Some(HypersyncTxBundle {
        block,
        transaction: tx,
        logs,
        traces,
    })
}

#[derive(Debug, Clone)]
pub struct HypersyncTxBundle {
    pub block: Block,
    pub transaction: Transaction,
    pub logs: Vec<Log>,
    pub traces: Vec<Trace>,
}

/// Convert a `HypersyncTxBundle` into an engine `RawTransaction`.
pub fn raw_transaction_from_bundle(
    bundle: &HypersyncTxBundle,
) -> Result<EngineRawTransaction, BoundaryError> {
    let block_number = bundle.block.number.unwrap_or_default();
    let tx_index = bundle
        .transaction
        .transaction_index
        .as_ref()
        .map(|idx| {
            let v: u64 = (*idx).into();
            v.min(u32::MAX as u64) as u32
        })
        .unwrap_or(0);
    let block_meta = RawBlockMeta {
        base_fee_per_gas: bundle
            .block
            .base_fee_per_gas
            .as_ref()
            .map(|q| slice_u256_be(q.as_ref())),
        miner: bundle
            .block
            .miner
            .as_ref()
            .and_then(|a| slice_addr(a.as_ref())),
    };
    raw_transaction_from_hypersync(
        block_number,
        tx_index,
        block_meta,
        &bundle.transaction,
        &bundle.logs,
        &bundle.traces,
    )
}


pub fn transaction_by_hash_query(tx_hash: &str) -> Result<Query, ReconstructionError> {
    Query::new()
        .from_block(0)
        .where_transactions(TransactionFilter::all().and_hash([tx_hash]).map_err(|err| {
            ReconstructionError::Provider(err.to_string())
        })?)
        .join_mode(JoinMode::JoinAll)
        .select_block_fields([
            BlockField::Number,
            BlockField::Timestamp,
            BlockField::Hash,
            BlockField::BaseFeePerGas,
            BlockField::Miner,
            BlockField::GasUsed,
            BlockField::GasLimit,
        ])
        .select_transaction_fields([
            TransactionField::Hash,
            TransactionField::From,
            TransactionField::To,
            TransactionField::Value,
            TransactionField::Input,
            TransactionField::BlockNumber,
            TransactionField::BlockHash,
            TransactionField::Gas,
            TransactionField::GasPrice,
            TransactionField::GasUsed,
            TransactionField::Nonce,
            TransactionField::Status,
            TransactionField::ContractAddress,
            TransactionField::Type,
            TransactionField::EffectiveGasPrice,
        ])
        .select_log_fields([
            LogField::TransactionHash,
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
            LogField::LogIndex,
            LogField::Removed,
        ])
        .select_trace_fields([
            TraceField::TransactionHash,
            TraceField::Type,
            TraceField::CallType,
            TraceField::From,
            TraceField::To,
            TraceField::Value,
            TraceField::TraceAddress,
            TraceField::Input,
            TraceField::Output,
            TraceField::Error,
            TraceField::Gas,
            TraceField::GasUsed,
            TraceField::Subtraces,
            TraceField::Address,
            TraceField::Sighash,
            TraceField::Author,
            TraceField::RewardType,
            TraceField::RefundAddress,
            TraceField::Balance,
        ])
        .pipe(Ok)
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T { f(self) }
}
impl<T> Pipe for T {}

#[derive(Clone, Debug)]
pub struct HypersyncProvider {
    chain_id: ChainId,
    client: Client,
    trace: Option<GethTraceClient>,
}

impl HypersyncProvider {
    pub fn new(
        chain_id: ChainId,
        hypersync_url: impl ToString,
        api_token: impl ToString,
        trace_url: Option<impl Into<String>>,
    ) -> Result<Self, ReconstructionError> {
        let client = Client::builder()
            .url(hypersync_url.to_string())
            .api_token(api_token.to_string())
            .build()
            .map_err(|err| ReconstructionError::Provider(err.to_string()))?;
        let trace = trace_url
            .map(|url| GethTraceClient::new(url, ProviderId::Chainnodes))
            .transpose()?;
        Ok(Self { chain_id, client, trace })
    }

    pub fn from_env(chain_id: ChainId) -> Result<Self, ReconstructionError> {
        let hypersync_url = std::env::var("HYPERSYNC_URL")
            .unwrap_or_else(|_| format!("https://{}.hypersync.xyz", chain_id.as_u64()));
        let api_token = std::env::var("ENVIO_API_TOKEN").unwrap_or_default();
        let trace_url = crate::reconstruction::trace_rpc::trace_rpc_url_from_env();
        Self::new(chain_id, hypersync_url, api_token, trace_url)
    }
}

#[async_trait]
impl ChainProvider for HypersyncProvider {
    fn chain_id(&self) -> ChainId {
        self.chain_id
    }

    fn provider_id(&self) -> ProviderId {
        self.trace
            .as_ref()
            .map(TraceRpc::provider_id)
            .unwrap_or_else(|| ProviderId::Custom("hypersync-only".to_string()))
    }

    async fn fetch_transaction(&self, tx_hash: B256) -> Result<EngineRawTransaction, ReconstructionError> {
        let hash = format!("{:#x}", tx_hash);
        let query = transaction_by_hash_query(&hash)?;
        let response = self
            .client
            .get(&query)
            .await
            .map_err(|err| ReconstructionError::Provider(err.to_string()))?;
        let bundle = bundle_from_response(&response, &hash)
            .ok_or(ReconstructionError::TransactionNotFound(tx_hash))?;
        raw_transaction_from_bundle(&bundle).map_err(ReconstructionError::from)
    }

    async fn fetch_trace(&self, tx_hash: B256) -> Result<NormalizedCallFrame, ReconstructionError> {
        let trace = self.trace.as_ref().ok_or_else(|| {
            ReconstructionError::Provider("trace RPC is not configured for this provider".to_string())
        })?;
        trace.trace_transaction(tx_hash).await.map_err(ReconstructionError::from)
    }
}
