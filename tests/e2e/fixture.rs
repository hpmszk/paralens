//! Fixture loading for E2E tests: deserialize JSON fixtures into engine RawTransactions.

use std::path::Path;

use alloy_primitives::{Address, B256, U256};
use paralens::engine::{RawLog, RawTrace, RawTransaction};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct FixtureEntry {
    pub address_label: String,
    pub address: String,
    pub expected_strategies: Vec<String>,
    pub tx: ReplayTx,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayTx {
    pub hash: String,
    pub block_number: u64,
    pub tx_index: u32,
    pub from: String,
    pub to: Option<String>,
    pub value: String,
    pub gas_used: String,
    pub effective_gas_price: String,
    pub base_fee: Option<String>,
    pub status: u8,
    pub logs: Vec<ReplayLog>,
    pub traces: Vec<ReplayTrace>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayLog {
    pub address: String,
    pub topics: Vec<String>,
    pub data: String,
    pub log_index: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayTrace {
    pub from: String,
    pub to: Option<String>,
    pub value: String,
    pub trace_address: Vec<u32>,
    pub error: Option<String>,
    pub trace_type: Option<String>,
    pub call_type: Option<String>,
    pub created_address: Option<String>,
}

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

pub fn replay_tx_to_raw(r: &ReplayTx) -> RawTransaction {
    let mut raw_logs: Vec<RawLog> = r
        .logs
        .iter()
        .map(|l| RawLog {
            address: to_addr(&l.address),
            topics: l.topics.iter().map(|t| to_topic(t)).collect(),
            data: hex_to_bytes(&l.data),
            log_index: l.log_index,
        })
        .collect();
    raw_logs.sort_by_key(|l| l.log_index);

    let mut raw_traces: Vec<RawTrace> = r
        .traces
        .iter()
        .map(|t| RawTrace {
            from: to_addr(&t.from),
            to: t.to.as_deref().map(to_addr),
            value: to_u256(&t.value),
            trace_address: t.trace_address.clone(),
            error: t.error.clone(),
            trace_type: t.trace_type.clone(),
            call_type: t.call_type.clone(),
            created_address: t.created_address.as_deref().map(to_addr),
        })
        .collect();
    raw_traces.sort_by(|a, b| {
        let n = a.trace_address.len().min(b.trace_address.len());
        for i in 0..n {
            match a.trace_address[i].cmp(&b.trace_address[i]) {
                std::cmp::Ordering::Equal => {}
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
        to: r.to.as_deref().map(to_addr),
        value: to_u256(&r.value),
        gas_used: to_u256(&r.gas_used),
        effective_gas_price: to_u256(&r.effective_gas_price),
        base_fee: r.base_fee.as_deref().map(to_u256),
        status: r.status,
        logs: raw_logs,
        traces: raw_traces,
    }
}

/// Load all E2E fixture entries from JSON.
/// Default path: tests/fixtures/e2e/txs.json (relative to CARGO_MANIFEST_DIR).
/// Override with E2E_FIXTURE_PATH env var.
pub fn load_e2e_fixtures(path_override: Option<&Path>) -> Vec<(FixtureEntry, RawTransaction)> {
    let path = path_override
        .map(std::borrow::ToOwned::to_owned)
        .unwrap_or_else(|| {
            let manifest =
                std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
            std::path::PathBuf::from(manifest).join("tests/fixtures/e2e/txs.json")
        });

    let contents = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return vec![],
    };

    let entries: Vec<FixtureEntry> = match serde_json::from_str(&contents) {
        Ok(e) => e,
        Err(_) => return vec![],
    };

    entries
        .into_iter()
        .map(|e| {
            let raw = replay_tx_to_raw(&e.tx);
            (e, raw)
        })
        .collect()
}

/// Load fixtures filtered by address label.
pub fn load_fixtures_for_label(label: &str) -> Vec<(FixtureEntry, RawTransaction)> {
    load_e2e_fixtures(None)
        .into_iter()
        .filter(|(e, _)| e.address_label == label)
        .collect()
}

// ---------------------------------------------------------------------------
// Golden fixtures (ground-truth, exact-match validation)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct GoldenFixture {
    pub tx_hash: String,
    pub expected_strategy: String,
    pub protocol: String,
    pub description: String,
    pub actual_strategy: Option<String>,
    pub activation_strength: Option<i32>,
    pub runner_up: Option<String>,
    pub margin: Option<i32>,
    pub match_status: String,
    pub tx: ReplayTx,
}

/// Load golden (ground-truth) fixtures from JSON.
/// Default path: tests/fixtures/e2e/golden.json.
/// Override with GOLDEN_FIXTURE_PATH env var.
pub fn load_golden_fixtures(path_override: Option<&Path>) -> Vec<GoldenFixture> {
    let path = path_override
        .map(std::borrow::ToOwned::to_owned)
        .unwrap_or_else(|| {
            let manifest =
                std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
            std::path::PathBuf::from(manifest).join("tests/fixtures/e2e/golden.json")
        });

    let contents = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return vec![],
    };

    match serde_json::from_str(&contents) {
        Ok(entries) => entries,
        Err(_) => vec![],
    }
}
