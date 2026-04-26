//! Layer 0: RawTransaction boundary and HyperSync conversion.
use alloy_primitives::{Address, B256, U256};
use std::cmp::Ordering;
use std::fmt;
use thiserror::Error;

/// Block header fields from HyperSync `Block`, when joined to the transaction.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RawBlockMeta {
    pub base_fee_per_gas: Option<U256>,
    pub miner: Option<Address>,
}

#[derive(Clone)]
pub struct RawTransaction {
    pub hash: B256,
    pub block_number: u64,
    pub tx_index: u32,
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub gas_used: U256,
    /// Effective gas price (e.g. EIP-1559). Used for GasAccounting metadata only (gas ≠ transfer).
    pub effective_gas_price: U256,
    /// Block base fee (EIP-1559). When set, used to split proposer_reward vs burned_base_fee.
    pub base_fee: Option<U256>,
    /// Block fee recipient (PoW miner / PoS proposer). Used for MEV / proposer payment attribution.
    pub miner: Option<Address>,
    pub status: u8,
    pub logs: Vec<RawLog>,
    pub traces: Vec<RawTrace>,
}

#[derive(Clone)]
pub struct RawLog {
    pub address: Address,
    pub topics: Vec<[u8; 32]>,
    pub data: Vec<u8>,
    pub log_index: u32,
}

#[derive(Clone)]
pub struct RawTrace {
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub trace_address: Vec<u32>,
    pub error: Option<String>,
    pub trace_type: Option<String>,
    pub call_type: Option<String>,
    pub created_address: Option<Address>,
    /// Reward trace beneficiary (block/uncle reward).
    pub author: Option<Address>,
    pub reward_type: Option<String>,
    pub refund_address: Option<Address>,
    /// Trace-reported balance (e.g. selfdestruct).
    pub balance: Option<U256>,
}

// Human-oriented `Debug` for LLDB / `dbg!` / logs: alloy `Address` in derived `Debug` is often
// shown as opaque `FixedBytes` internals in the IDE; local wrappers satisfy orphan rules.
struct DbgAddr<'a>(&'a Address);
impl fmt::Debug for DbgAddr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

struct DbgOptAddr<'a>(&'a Option<Address>);
impl fmt::Debug for DbgOptAddr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => f.write_str("None"),
            Some(a) => write!(f, "Some({:#x})", a),
        }
    }
}

struct DbgB256<'a>(&'a B256);
impl fmt::Debug for DbgB256<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

struct DbgU256<'a>(&'a U256);
impl fmt::Debug for DbgU256<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

struct DbgOptU256<'a>(&'a Option<U256>);
impl fmt::Debug for DbgOptU256<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => f.write_str("None"),
            Some(u) => write!(f, "Some({:#x})", u),
        }
    }
}

struct DbgTopic<'a>(&'a [u8; 32]);
impl fmt::Debug for DbgTopic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{}", hex::encode(self.0))
    }
}

struct DbgTopics<'a>(&'a [[u8; 32]]);
impl fmt::Debug for DbgTopics<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut list = f.debug_list();
        for t in self.0 {
            list.entry(&DbgTopic(t));
        }
        list.finish()
    }
}

struct DbgByteSlice<'a>(&'a [u8]);
impl fmt::Debug for DbgByteSlice<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0;
        if b.is_empty() {
            return write!(f, "<empty>");
        }
        const MAX: usize = 48;
        if b.len() <= MAX {
            write!(f, "0x{} ({} bytes)", hex::encode(b), b.len())
        } else {
            write!(
                f,
                "0x{}… ({} bytes)",
                hex::encode(&b[..MAX]),
                b.len()
            )
        }
    }
}

impl fmt::Debug for RawBlockMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawBlockMeta")
            .field("base_fee_per_gas", &DbgOptU256(&self.base_fee_per_gas))
            .field("miner", &DbgOptAddr(&self.miner))
            .finish()
    }
}

impl fmt::Debug for RawTransaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawTransaction")
            .field("hash", &DbgB256(&self.hash))
            .field("block_number", &self.block_number)
            .field("tx_index", &self.tx_index)
            .field("from", &DbgAddr(&self.from))
            .field("to", &DbgOptAddr(&self.to))
            .field("value", &DbgU256(&self.value))
            .field("gas_used", &DbgU256(&self.gas_used))
            .field("effective_gas_price", &DbgU256(&self.effective_gas_price))
            .field("base_fee", &DbgOptU256(&self.base_fee))
            .field("miner", &DbgOptAddr(&self.miner))
            .field("status", &self.status)
            .field("logs", &self.logs)
            .field("traces", &self.traces)
            .finish()
    }
}

impl fmt::Debug for RawLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawLog")
            .field("address", &DbgAddr(&self.address))
            .field("topics", &DbgTopics(&self.topics))
            .field("data", &DbgByteSlice(&self.data))
            .field("log_index", &self.log_index)
            .finish()
    }
}

impl fmt::Debug for RawTrace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawTrace")
            .field("from", &DbgAddr(&self.from))
            .field("to", &DbgOptAddr(&self.to))
            .field("value", &DbgU256(&self.value))
            .field("trace_address", &self.trace_address)
            .field("error", &self.error)
            .field("trace_type", &self.trace_type)
            .field("call_type", &self.call_type)
            .field("created_address", &DbgOptAddr(&self.created_address))
            .field("author", &DbgOptAddr(&self.author))
            .field("reward_type", &self.reward_type)
            .field("refund_address", &DbgOptAddr(&self.refund_address))
            .field("balance", &DbgOptU256(&self.balance))
            .finish()
    }
}

/// Readable `0x…` address for debugger **Watch** / console (full path: `paralens::engine::boundary::fmt_addr`).
#[allow(dead_code)]
#[inline]
pub fn fmt_addr(a: &Address) -> String {
    format!("{:#x}", a)
}

/// Same as [`fmt_addr`] for `Option<Address>`.
#[allow(dead_code)]
#[inline]
pub fn fmt_addr_opt(a: &Option<Address>) -> String {
    match a {
        None => "None".to_string(),
        Some(x) => format!("{:#x}", x),
    }
}

#[derive(Error, Debug)]
pub enum BoundaryError {
    #[error("missing tx hash")]
    MissingHash,
}

fn b32(b: &[u8]) -> Option<B256> {
    if b.len() < 32 {
        return None;
    }
    Some(B256::from_slice(&b[b.len() - 32..]))
}
fn addr20(b: &[u8]) -> Option<Address> {
    if b.len() < 20 {
        return None;
    }
    Some(Address::from_slice(&b[b.len() - 20..]))
}
fn u256_be(b: &[u8]) -> U256 {
    if b.is_empty() {
        return U256::ZERO;
    }
    let b = if b.len() > 32 { &b[b.len() - 32..] } else { b };
    U256::from_be_slice(b)
}
fn cmp_trace_addr(a: &[u32], b: &[u32]) -> Ordering {
    let n = a.len().min(b.len());
    for i in 0..n {
        match a[i].cmp(&b[i]) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

pub fn sort_traces_depth_first(traces: &mut [RawTrace]) {
    traces.sort_by(|a, b| cmp_trace_addr(&a.trace_address, &b.trace_address));
}
pub fn sort_logs_by_index(logs: &mut [RawLog]) {
    logs.sort_by_key(|l| l.log_index);
}

pub fn raw_transaction_from_hypersync(
    block_number: u64,
    tx_index: u32,
    block_meta: RawBlockMeta,
    tx: &hypersync_client::simple_types::Transaction,
    logs: &[hypersync_client::simple_types::Log],
    traces: &[hypersync_client::simple_types::Trace],
) -> Result<RawTransaction, BoundaryError> {
    let hash = tx
        .hash
        .as_ref()
        .and_then(|h| b32(h.as_ref()))
        .ok_or(BoundaryError::MissingHash)?;
    let from = tx
        .from
        .as_ref()
        .and_then(|a| addr20(a.as_ref()))
        .unwrap_or(Address::ZERO);
    let to = tx.to.as_ref().and_then(|a| addr20(a.as_ref()));
    let value = u256_be(tx.value.as_ref().map(|q| q.as_ref()).unwrap_or(&[]));
    let gas_used = u256_be(tx.gas_used.as_ref().map(|q| q.as_ref()).unwrap_or(&[]));
    let effective_gas_price = u256_be(
        tx.effective_gas_price
            .as_ref()
            .map(|q| q.as_ref())
            .unwrap_or(&[]),
    );
    let status = tx.status.as_ref().map(|s| s.to_u8()).unwrap_or(0);
    let mut raw_logs: Vec<RawLog> = logs
        .iter()
        .filter_map(|l| {
            let address = l.address.as_ref().and_then(|a| addr20(a.as_ref()))?;
            let topics: Vec<[u8; 32]> = l
                .topics
                .iter()
                .filter_map(|t| {
                    t.as_ref().and_then(|d| {
                        let b = d.as_ref();
                        if b.len() >= 32 {
                            let mut arr = [0u8; 32];
                            arr.copy_from_slice(&b[b.len() - 32..]);
                            Some(arr)
                        } else {
                            None
                        }
                    })
                })
                .collect();
            let data = l
                .data
                .as_ref()
                .map(|d| d.as_ref().to_vec())
                .unwrap_or_default();
            let log_index = l
                .log_index
                .as_ref()
                .map(|n| {
                    let v: u64 = (*n).into();
                    v.min(u32::MAX as u64) as u32
                })
                .unwrap_or(0);
            Some(RawLog {
                address,
                topics,
                data,
                log_index,
            })
        })
        .collect();
    sort_logs_by_index(&mut raw_logs);
    let mut raw_traces: Vec<RawTrace> = traces
        .iter()
        .filter_map(|t| {
            let from = t
                .from
                .as_ref()
                .and_then(|a| addr20(a.as_ref()))
                .unwrap_or(Address::ZERO);
            let to = t.to.as_ref().and_then(|a| addr20(a.as_ref()));
            let value = u256_be(t.value.as_ref().map(|q| q.as_ref()).unwrap_or(&[]));
            let trace_address: Vec<u32> = t
                .trace_address
                .as_ref()
                .map(|v| v.iter().map(|n| (*n).min(u32::MAX as u64) as u32).collect())
                .unwrap_or_default();
            let error = t.error.as_ref().map(|s| s.to_string());
            let trace_type = t.type_.as_ref().map(|s| s.to_string());
            let call_type = t.call_type.as_ref().map(|s| s.to_string());
            let created_address = t.address.as_ref().and_then(|a| addr20(a.as_ref()));
            let author = t.author.as_ref().and_then(|a| addr20(a.as_ref()));
            let reward_type = t.reward_type.as_ref().map(|s| s.to_string());
            let refund_address = t
                .refund_address
                .as_ref()
                .and_then(|a| addr20(a.as_ref()));
            let balance = t
                .balance
                .as_ref()
                .map(|q| u256_be(q.as_ref()));
            Some(RawTrace {
                from,
                to,
                value,
                trace_address,
                error,
                trace_type,
                call_type,
                created_address,
                author,
                reward_type,
                refund_address,
                balance,
            })
        })
        .collect();
    sort_traces_depth_first(&mut raw_traces);
    Ok(RawTransaction {
        hash,
        block_number,
        tx_index,
        from,
        to,
        value,
        gas_used,
        effective_gas_price,
        base_fee: block_meta.base_fee_per_gas,
        miner: block_meta.miner,
        status,
        logs: raw_logs,
        traces: raw_traces,
    })
}
