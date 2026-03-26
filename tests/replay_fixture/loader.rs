//! Load replay fixtures from JSON and convert to engine RawTransaction.

use std::path::Path;

use alloy_primitives::{Address, B256, U256};
use paralens::engine::{RawLog, RawTrace, RawTransaction};

use super::schema::{ReplayLog, ReplayTrace, ReplayTx};

fn hex_to_bytes(s: &str) -> Vec<u8> {
    let s = s.trim_start_matches("0x");
    hex::decode(s).unwrap_or_default()
}

fn to_b256(s: &str) -> B256 {
    let b = hex_to_bytes(s);
    if b.len() >= 32 {
        B256::from_slice(&b[b.len() - 32..])
    } else {
        B256::ZERO
    }
}

fn to_addr(s: &str) -> Address {
    let b = hex_to_bytes(s);
    if b.len() >= 20 {
        Address::from_slice(&b[b.len() - 20..])
    } else {
        Address::ZERO
    }
}

fn to_u256(s: &str) -> U256 {
    let b = hex_to_bytes(s);
    if b.is_empty() {
        return U256::ZERO;
    }
    let b = if b.len() > 32 {
        &b[b.len() - 32..]
    } else {
        b.as_slice()
    };
    U256::from_be_slice(b)
}

fn to_topic(s: &str) -> [u8; 32] {
    let b = hex_to_bytes(s);
    let mut out = [0u8; 32];
    if b.len() >= 32 {
        out.copy_from_slice(&b[b.len() - 32..]);
    } else if !b.is_empty() {
        out[32 - b.len()..].copy_from_slice(&b);
    }
    out
}

fn log_to_raw(l: &ReplayLog) -> RawLog {
    RawLog {
        address: to_addr(&l.address),
        topics: l.topics.iter().map(|t| to_topic(t)).collect(),
        data: hex_to_bytes(&l.data),
        log_index: l.log_index,
    }
}

fn trace_to_raw(t: &ReplayTrace) -> RawTrace {
    RawTrace {
        from: to_addr(&t.from),
        to: t.to.as_deref().map(|s| to_addr(s)),
        value: to_u256(&t.value),
        trace_address: t.trace_address.clone(),
        error: t.error.clone(),
        trace_type: t.trace_type.clone(),
        call_type: t.call_type.clone(),
        created_address: t.created_address.as_deref().map(|s| to_addr(s)),
        author: t.author.as_deref().map(|s| to_addr(s)),
        reward_type: t.reward_type.clone(),
        refund_address: t.refund_address.as_deref().map(|s| to_addr(s)),
        balance: t.balance.as_deref().map(|s| to_u256(s)),
    }
}

pub fn replay_tx_to_raw(r: &ReplayTx) -> RawTransaction {
    let mut raw_logs: Vec<RawLog> = r.logs.iter().map(log_to_raw).collect();
    raw_logs.sort_by_key(|l| l.log_index);
    let mut raw_traces: Vec<RawTrace> = r.traces.iter().map(trace_to_raw).collect();
    raw_traces.sort_by(|a, b| {
        use std::cmp::Ordering;
        let n = a.trace_address.len().min(b.trace_address.len());
        for i in 0..n {
            match a.trace_address[i].cmp(&b.trace_address[i]) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        a.trace_address.len().cmp(&b.trace_address.len())
    });
    RawTransaction {
        hash: to_b256(&r.hash),
        block_number: r.block_number,
        tx_index: r.tx_index,
        from: to_addr(&r.from),
        to: r.to.as_deref().map(|s| to_addr(s)),
        value: to_u256(&r.value),
        gas_used: to_u256(&r.gas_used),
        effective_gas_price: to_u256(&r.effective_gas_price),
        base_fee: r.base_fee.as_deref().map(|s| to_u256(s)),
        miner: r.miner.as_deref().map(|s| to_addr(s)),
        status: r.status,
        logs: raw_logs,
        traces: raw_traces,
    }
}

/// Load replay transactions from a JSON file. Returns empty vec if file missing or invalid.
/// Path: use env REPLAY_FIXTURE_PATH or default tests/fixtures/replay/txs.json (relative to Cargo manifest).
pub fn load_replay_txs(path_override: Option<&Path>) -> Vec<RawTransaction> {
    let path = path_override
        .map(std::borrow::ToOwned::to_owned)
        .unwrap_or_else(|| {
            let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
            std::path::PathBuf::from(manifest).join("tests/fixtures/replay/txs.json")
        });
    let contents = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let entries: Vec<ReplayTx> = match serde_json::from_str(&contents) {
        Ok(e) => e,
        Err(_) => return vec![],
    };
    entries.iter().map(replay_tx_to_raw).collect()
}
