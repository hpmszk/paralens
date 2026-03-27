//! Layer 0: RawTransaction boundary and HyperSync conversion.
use alloy_primitives::{Address, B256, U256};
use std::cmp::Ordering;
use thiserror::Error;

/// Block header fields from HyperSync `Block`, when joined to the transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawBlockMeta {
    pub base_fee_per_gas: Option<U256>,
    pub miner: Option<Address>,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub struct RawLog {
    pub address: Address,
    pub topics: Vec<[u8; 32]>,
    pub data: Vec<u8>,
    pub log_index: u32,
}

#[derive(Clone, Debug)]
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
