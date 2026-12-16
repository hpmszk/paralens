//! Envio HyperSync source: blocks, transactions with receipt fields, logs and
//! Parity-style traces, by block range.
//!
//! HyperSync does not report finality, so heads (and block hashes for reorg
//! checks) come from a chain-id-checked JSON-RPC endpoint.

use alloy_primitives::{Address, Bytes, B256, U256};
use async_trait::async_trait;
use hypersync_client::format::{Address as HsAddress, Data, Hash as HsHash, Quantity};
use hypersync_client::net_types::{
    block::BlockField, log::LogField, query::Query, trace::TraceField,
    transaction::TransactionField, LogFilter, TraceFilter, TransactionFilter,
};
use hypersync_client::simple_types::{
    Block as HsBlock, Log as HsLog, Trace as HsTrace, Transaction as HsTx,
};
use hypersync_client::Client;
use paralens_facts::{
    Block, BlockRange, CallType, Contract, Coverage, FactBatch, Log, Table, Trace, TraceKind,
    Transaction,
};

use crate::derive::contracts_from_traces;
use crate::rpc::JsonRpc;
use crate::source::{Heads, Source, SourceError};

/// Default HyperSync endpoint for a chain.
#[must_use]
/// HyperSync endpoint for a chain. Traces are served from separate
/// `*-traces` endpoints (a paid add-on); the plain endpoints answer trace
/// queries with no rows, which validation refuses (every transaction needs
/// its root trace).
pub fn default_url(chain_id: u64, traces: bool) -> Option<&'static str> {
    match (chain_id, traces) {
        (1, false) => Some("https://eth.hypersync.xyz"),
        (1, true) => Some("https://eth-traces.hypersync.xyz"),
        (8453, false) => Some("https://base.hypersync.xyz"),
        (8453, true) => Some("https://base-traces.hypersync.xyz"),
        _ => None,
    }
}

pub struct HyperSyncSource {
    client: Client,
    rpc: JsonRpc,
    traces: bool,
}

fn transport(e: impl std::fmt::Display) -> SourceError {
    // HyperSync errors can repeat the request URL; keep only the first line.
    let text = e.to_string();
    SourceError::Transport(format!(
        "hypersync: {}",
        text.lines().next().unwrap_or("error")
    ))
}

impl HyperSyncSource {
    /// Connect to HyperSync and to a JSON-RPC endpoint for heads; both must
    /// report `declared` as their chain id (I10).
    ///
    /// `traces` asks for call traces; set it only where HyperSync serves them.
    ///
    /// # Errors
    /// Returns an error on a chain mismatch or a connection failure.
    pub async fn connect(
        url: &str,
        token: String,
        rpc_url: &str,
        declared: u64,
        traces: bool,
    ) -> Result<Self, SourceError> {
        let client = Client::builder()
            .url(url)
            .api_token(token)
            .build()
            .map_err(transport)?;
        let reported = client.get_chain_id().await.map_err(transport)?;
        paralens_verify::chain::check_reported_chain(declared, reported)
            .map_err(|e| SourceError::Invalid(format!("hypersync: {e}")))?;
        let rpc = JsonRpc::new(rpc_url);
        let reported = rpc.chain_id().await?;
        paralens_verify::chain::check_reported_chain(declared, reported)
            .map_err(|e| SourceError::Invalid(format!("rpc: {e}")))?;
        Ok(Self {
            client,
            rpc,
            traces,
        })
    }

    fn query(&self, from: u64, to_excl: u64) -> Query {
        let mut q = Query::new()
            .from_block(from)
            .to_block_excl(to_excl)
            .include_all_blocks()
            .where_transactions(TransactionFilter::all())
            .where_logs(LogFilter::all())
            .select_block_fields([
                BlockField::Number,
                BlockField::Hash,
                BlockField::ParentHash,
                BlockField::Timestamp,
                BlockField::Miner,
                BlockField::GasUsed,
                BlockField::GasLimit,
                BlockField::BaseFeePerGas,
            ])
            .select_transaction_fields([
                TransactionField::BlockNumber,
                TransactionField::BlockHash,
                TransactionField::TransactionIndex,
                TransactionField::Hash,
                TransactionField::From,
                TransactionField::To,
                TransactionField::Value,
                TransactionField::Input,
                TransactionField::Nonce,
                TransactionField::Gas,
                TransactionField::GasPrice,
                TransactionField::EffectiveGasPrice,
                TransactionField::Type,
                TransactionField::Status,
                TransactionField::GasUsed,
                TransactionField::ContractAddress,
            ])
            .select_log_fields([
                LogField::BlockNumber,
                LogField::BlockHash,
                LogField::TransactionIndex,
                LogField::TransactionHash,
                LogField::LogIndex,
                LogField::Address,
                LogField::Topic0,
                LogField::Topic1,
                LogField::Topic2,
                LogField::Topic3,
                LogField::Data,
            ]);
        if self.traces {
            q = q.where_traces(TraceFilter::all()).select_trace_fields([
                TraceField::BlockNumber,
                TraceField::BlockHash,
                TraceField::TransactionHash,
                TraceField::TransactionPosition,
                TraceField::Type,
                TraceField::CallType,
                TraceField::From,
                TraceField::To,
                TraceField::Value,
                TraceField::Input,
                TraceField::Init,
                TraceField::Output,
                TraceField::Code,
                TraceField::Address,
                TraceField::ActionAddress,
                TraceField::RefundAddress,
                TraceField::Balance,
                TraceField::Author,
                TraceField::GasUsed,
                TraceField::Subtraces,
                TraceField::TraceAddress,
                TraceField::Error,
            ]);
        }
        q
    }
}

fn addr(a: &HsAddress) -> Address {
    Address::from_slice(a.as_ref())
}
fn hash(h: &HsHash) -> B256 {
    B256::from_slice(h.as_ref())
}
fn data(d: &Data) -> Bytes {
    Bytes::copy_from_slice(d.as_ref())
}
fn u256(q: &Quantity) -> Result<U256, SourceError> {
    let b = q.as_ref();
    if b.len() > 32 {
        return Err(SourceError::Invalid("quantity wider than 256 bits".into()));
    }
    Ok(U256::from_be_slice(b))
}
fn u64q(q: &Quantity) -> Result<u64, SourceError> {
    u64::try_from(u256(q)?).map_err(|_| SourceError::Invalid("quantity wider than 64 bits".into()))
}
fn u32n(v: u64, what: &str) -> Result<u32, SourceError> {
    u32::try_from(v).map_err(|_| SourceError::Invalid(format!("{what} {v} out of range")))
}
fn need<T>(v: Option<T>, what: &str) -> Result<T, SourceError> {
    v.ok_or_else(|| SourceError::Invalid(format!("hypersync row without {what}")))
}

/// Convert HyperSync rows for `range` into facts (contracts not yet derived).
///
/// # Errors
/// Returns [`SourceError::Invalid`] when a required field is missing.
pub fn convert(
    range: BlockRange,
    traces_on: bool,
    blocks: &[HsBlock],
    txs: &[HsTx],
    logs: &[HsLog],
    traces: &[HsTrace],
) -> Result<FactBatch, SourceError> {
    let mut batch = FactBatch::new(range, &Table::ALL, Coverage { traces: traces_on });
    let mut tx_count = std::collections::BTreeMap::<u64, u32>::new();
    for t in txs {
        let n = u64::from(need(t.block_number, "tx block number")?);
        *tx_count.entry(n).or_default() += 1;
        batch.transactions.push(Transaction {
            block_number: n,
            block_hash: hash(need(t.block_hash.as_ref(), "tx block hash")?),
            tx_index: u32n(
                u64::from(need(t.transaction_index, "tx index")?),
                "tx index",
            )?,
            tx_hash: hash(need(t.hash.as_ref(), "tx hash")?),
            from: addr(need(t.from.as_ref(), "tx from")?),
            to: t.to.as_ref().map(addr),
            value: t.value.as_ref().map(u256).transpose()?.unwrap_or_default(),
            input: t.input.as_ref().map(data).unwrap_or_default(),
            nonce: u64q(need(t.nonce.as_ref(), "tx nonce")?)?,
            gas_limit: u64q(need(t.gas.as_ref(), "tx gas")?)?,
            gas_price: t
                .effective_gas_price
                .as_ref()
                .or(t.gas_price.as_ref())
                .map(u256)
                .transpose()?,
            tx_type: t.type_.map_or(0, |ty| u32::from(ty.0)),
            status: t
                .status
                .map(|s| matches!(s, hypersync_client::format::TransactionStatus::Success)),
            gas_used: t.gas_used.as_ref().map(u64q).transpose()?,
            contract_address: t.contract_address.as_ref().map(addr),
        });
    }
    for b in blocks {
        let n = need(b.number, "block number")?;
        batch.blocks.push(Block {
            block_number: n,
            block_hash: hash(need(b.hash.as_ref(), "block hash")?),
            parent_hash: hash(need(b.parent_hash.as_ref(), "parent hash")?),
            timestamp: u64q(need(b.timestamp.as_ref(), "timestamp")?)?,
            miner: addr(need(b.miner.as_ref(), "miner")?),
            gas_used: u64q(need(b.gas_used.as_ref(), "gas used")?)?,
            gas_limit: u64q(need(b.gas_limit.as_ref(), "gas limit")?)?,
            base_fee_per_gas: b.base_fee_per_gas.as_ref().map(u256).transpose()?,
            // HyperSync blocks carry no transaction count; it is the count of
            // transaction rows returned for the block.
            tx_count: tx_count.get(&n).copied().unwrap_or(0),
        });
    }
    for l in logs {
        let topic = |i: usize| l.topics.get(i).and_then(|t| t.as_ref()).map(hash);
        batch.logs.push(Log {
            block_number: u64::from(need(l.block_number, "log block")?),
            block_hash: hash(need(l.block_hash.as_ref(), "log block hash")?),
            tx_index: u32n(
                u64::from(need(l.transaction_index, "log tx index")?),
                "log tx index",
            )?,
            tx_hash: hash(need(l.transaction_hash.as_ref(), "log tx hash")?),
            log_index: u32n(u64::from(need(l.log_index, "log index")?), "log index")?,
            address: addr(need(l.address.as_ref(), "log address")?),
            topic0: topic(0),
            topic1: topic(1),
            topic2: topic(2),
            topic3: topic(3),
            data: l.data.as_ref().map(data).unwrap_or_default(),
        });
    }
    if traces_on {
        for t in traces {
            batch.traces.push(convert_trace(t)?);
        }
        batch.contracts = contracts_from_traces(&batch.transactions, &batch.traces);
    }
    batch.normalize();
    Ok(batch)
}

fn convert_trace(t: &HsTrace) -> Result<Trace, SourceError> {
    let kind_text = t.type_.as_deref().unwrap_or("call");
    let kind = TraceKind::parse(kind_text)
        .ok_or_else(|| SourceError::Invalid(format!("unknown trace type {kind_text:?}")))?;
    let (call_type, from, to, value, input, output) = match kind {
        TraceKind::Call => (
            t.call_type.as_deref().and_then(CallType::parse),
            t.from.as_ref().map(addr),
            t.to.as_ref().map(addr),
            t.value.as_ref(),
            t.input.as_ref().map(data),
            t.output.as_ref().map(data),
        ),
        TraceKind::Create => (
            Some(CallType::Create),
            t.from.as_ref().map(addr),
            t.address.as_ref().or(t.action_address.as_ref()).map(addr),
            t.value.as_ref(),
            t.init.as_ref().map(data),
            t.code.as_ref().map(data),
        ),
        TraceKind::Selfdestruct => (
            None,
            t.action_address.as_ref().or(t.address.as_ref()).map(addr),
            t.refund_address.as_ref().map(addr),
            t.balance.as_ref(),
            None,
            None,
        ),
        TraceKind::Reward => (
            None,
            None,
            t.author.as_ref().map(addr),
            t.value.as_ref(),
            None,
            None,
        ),
    };
    Ok(Trace {
        block_number: need(t.block_number, "trace block")?,
        block_hash: hash(need(t.block_hash.as_ref(), "trace block hash")?),
        tx_index: t
            .transaction_position
            .map(|p| u32n(p, "trace tx index"))
            .transpose()?,
        tx_hash: t.transaction_hash.as_ref().map(hash),
        trace_address: t
            .trace_address
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|x| u32n(x, "trace address"))
            .collect::<Result<_, _>>()?,
        subtraces: u32n(t.subtraces.unwrap_or(0), "subtraces")?,
        kind,
        call_type,
        from,
        to,
        value: value.map(u256).transpose()?.unwrap_or_default(),
        input,
        output,
        gas_used: t.gas_used.as_ref().map(u64q).transpose()?,
        error: t.error.clone(),
    })
}

#[async_trait]
impl Source for HyperSyncSource {
    fn name(&self) -> String {
        if self.traces {
            "hypersync+trace".into()
        } else {
            "hypersync".into()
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
        self.client.get_chain_id().await.map_err(transport)
    }

    async fn heads(&self) -> Result<Heads, SourceError> {
        let rpc = self.rpc.heads().await?;
        let indexed = self.client.get_height().await.map_err(transport)?;
        // Only what HyperSync has indexed can be fetched from it.
        Ok(Heads {
            latest: rpc.latest.min(indexed),
            finalized: rpc.finalized.min(indexed),
        })
    }

    async fn block_hash(&self, number: u64) -> Result<Option<B256>, SourceError> {
        self.rpc.block_hash(number).await
    }

    async fn fetch(&self, range: BlockRange) -> Result<FactBatch, SourceError> {
        let (mut blocks, mut txs, mut logs, mut traces) = (vec![], vec![], vec![], vec![]);
        let mut cursor = range.start;
        while cursor < range.end {
            let resp = self
                .client
                .get(&self.query(cursor, range.end))
                .await
                .map_err(transport)?;
            blocks.extend(resp.data.blocks.into_iter().flatten());
            txs.extend(resp.data.transactions.into_iter().flatten());
            logs.extend(resp.data.logs.into_iter().flatten());
            traces.extend(resp.data.traces.into_iter().flatten());
            if resp.next_block <= cursor {
                return Err(SourceError::Transport(format!(
                    "hypersync made no progress past block {cursor}"
                )));
            }
            cursor = resp.next_block;
        }
        let mut batch = convert(range, self.traces, &blocks, &txs, &logs, &traces)?;
        if !self.traces {
            // Top-level deployments only, with code read at the deployment block.
            let deployments: Vec<Transaction> = batch
                .transactions
                .iter()
                .filter(|t| t.contract_address.is_some() && t.status != Some(false))
                .cloned()
                .collect();
            for tx in deployments {
                let address = tx.contract_address.expect("filtered above");
                let code = self.rpc.code_at(address, tx.block_number).await?;
                batch.contracts.push(Contract::new(
                    tx.block_number,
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
        }
        Ok(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fh<const N: usize>(b: u8) -> hypersync_client::format::FixedSizeData<N> {
        [b; N].into()
    }

    #[test]
    fn converts_rows_and_derives_contracts() {
        let block = HsBlock {
            number: Some(7),
            hash: Some(fh(7)),
            parent_hash: Some(fh(6)),
            timestamp: Some(Quantity::from(100u64)),
            miner: Some(fh(1)),
            gas_used: Some(Quantity::from(1u64)),
            gas_limit: Some(Quantity::from(2u64)),
            ..HsBlock::default()
        };
        let tx = HsTx {
            block_number: Some(7u64.into()),
            block_hash: Some(fh(7)),
            transaction_index: Some(0u64.into()),
            hash: Some(fh(0xaa)),
            from: Some(fh(0xee)),
            nonce: Some(Quantity::from(0u64)),
            gas: Some(Quantity::from(21_000u64)),
            status: Some(hypersync_client::format::TransactionStatus::Success),
            ..HsTx::default()
        };
        let create = HsTrace {
            block_number: Some(7),
            block_hash: Some(fh(7)),
            transaction_hash: Some(fh(0xaa)),
            transaction_position: Some(0),
            type_: Some("create".into()),
            from: Some(fh(0xfa)),
            address: Some(fh(0xc1)),
            init: Some(vec![0x60u8, 0x00].into()),
            code: Some(vec![0x00u8].into()),
            trace_address: Some(vec![0]),
            ..HsTrace::default()
        };
        // The root frame: the transaction calling the factory 0xfa.
        let root = HsTrace {
            block_number: Some(7),
            block_hash: Some(fh(7)),
            transaction_hash: Some(fh(0xaa)),
            transaction_position: Some(0),
            type_: Some("call".into()),
            call_type: Some("call".into()),
            from: Some(fh(0xee)),
            to: Some(fh(0xfa)),
            subtraces: Some(1),
            trace_address: Some(vec![]),
            ..HsTrace::default()
        };
        // Without the root frame the batch is incomplete and must be refused.
        let partial = convert(
            BlockRange::new(7, 8),
            true,
            std::slice::from_ref(&block),
            std::slice::from_ref(&tx),
            &[],
            std::slice::from_ref(&create),
        )
        .unwrap();
        assert!(paralens_facts::validate(&partial).is_err());
        let batch = convert(
            BlockRange::new(7, 8),
            true,
            &[block],
            &[tx],
            &[],
            &[root, create],
        )
        .unwrap();
        paralens_facts::validate(&batch).unwrap();
        assert_eq!(batch.blocks[0].tx_count, 1);
        assert_eq!(batch.transactions[0].status, Some(true));
        assert_eq!(batch.contracts.len(), 1);
        assert_eq!(batch.contracts[0].address, Address::repeat_byte(0xc1));
        assert_eq!(batch.contracts[0].factory, Address::repeat_byte(0xfa));
        assert_eq!(batch.contracts[0].deployer, Address::repeat_byte(0xee));
    }
}
