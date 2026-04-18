//! Run the full pipeline (L0–L6) on real mainnet transactions and report results.
//!
//! Usage (fetch from HyperSync; requires ENVIO_API_TOKEN):
//!   cargo run --bin replay_audit -- --input tests/fixtures/replay/audit_hashes.txt
//!   cargo run --bin replay_audit -- --input audit_hashes.txt --report csv
//!
//! Usage (replay from existing JSON fixture; no network):
//!   cargo run --bin replay_audit -- --replay tests/fixtures/replay/txs.json
//!
//! Hash file format: one hash per line; optional second column = expected strategy (e.g. SpotTrade).
//! Lines starting with # are ignored.

use hypersync_client::Client;
use paralens::{ingest, query::transaction_by_hash_query, run_with_semantic, SemanticStrategy};
use std::path::Path;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";

#[derive(Debug, Clone)]
struct AuditRow {
    hash: String,
    expected: Option<String>,
    outcome: String,
    transfer_count: usize,
    primitive_kinds: Vec<String>,
    strategy: Option<String>,
    activation_strength: Option<i32>,
    runner_up: Option<String>,
    runner_up_strength: Option<i32>,
    margin: Option<i32>,
    activated_count: usize,
    composite: bool,
    conservation_warnings: usize,
    status: String,
    error: Option<String>,
}

fn strategy_display(s: Option<SemanticStrategy>) -> Option<String> {
    s.map(|x| format!("{:?}", x))
}

fn error_row(hash: &str, expected: Option<&str>, msg: String) -> AuditRow {
    AuditRow {
        hash: hash.to_string(),
        expected: expected.map(String::from),
        outcome: "?".to_string(),
        transfer_count: 0,
        primitive_kinds: vec![],
        strategy: None,
        activation_strength: None,
        runner_up: None,
        runner_up_strength: None,
        margin: None,
        activated_count: 0,
        composite: false,
        conservation_warnings: 0,
        status: "ERROR".to_string(),
        error: Some(msg),
    }
}

fn parse_expected(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    Some(s.to_string())
}

fn load_hashes(path: &Path) -> Vec<(String, Option<String>)> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let mut out = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let hash = line.trim_start_matches("0x").trim();
        let hash = if hash.len() >= 64 {
            format!("0x{}", hash)
        } else {
            continue;
        };
        let rest = line
            .split_ascii_whitespace()
            .nth(1)
            .and_then(parse_expected);
        out.push((hash, rest));
    }
    out
}

async fn audit_one_fetch(client: &Client, hash: &str, expected: Option<&str>) -> AuditRow {
    let query = match transaction_by_hash_query(hash) {
        Ok(q) => q,
        Err(e) => return error_row(hash, expected, format!("query: {}", e)),
    };
    let response = match client.get(&query).await {
        Ok(r) => r,
        Err(e) => return error_row(hash, expected, format!("fetch: {}", e)),
    };
    let bundle = match ingest::bundle_from_response(&response, hash) {
        Some(b) => b,
        None => return error_row(hash, expected, "tx not in response".to_string()),
    };
    let raw = match ingest::raw_transaction_from_bundle(&bundle) {
        Ok(r) => r,
        Err(e) => return error_row(hash, expected, format!("boundary: {}", e)),
    };

    let (outcome, _gas, _movements, transfers, flow, primitives, semantic, _) =
        run_with_semantic(raw, None);

    let outcome_str = match outcome {
        paralens::ExecutionOutcome::Success { .. } => "Success",
        paralens::ExecutionOutcome::Reverted { .. } => "Reverted",
    };
    let primitive_kinds: Vec<String> = primitives.iter().map(|p| format!("{:?}", p.kind)).collect();
    let strategy = strategy_display(semantic.semantic_strategy);
    let conservation_warnings = flow.conservation_warnings.len();

    let status = match expected {
        None => "OK",
        Some(exp) => {
            let got = strategy.as_deref().unwrap_or("(none)");
            if exp.eq_ignore_ascii_case(got) {
                "OK"
            } else {
                "MISMATCH"
            }
        }
    };

    let sr = &semantic.strategy_result;
    let activation_strength = sr.primary.as_ref().map(|a| a.activation_strength);
    let mut sorted_activated: Vec<_> = sr.activated.iter().collect();
    sorted_activated.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
    let runner_up = sorted_activated.get(1).map(|a| format!("{:?}", a.strategy));
    let runner_up_strength = sorted_activated.get(1).map(|a| a.activation_strength);
    let margin = match (activation_strength, runner_up_strength) {
        (Some(p), Some(r)) => Some(p - r),
        _ => None,
    };

    AuditRow {
        hash: hash.to_string(),
        expected: expected.map(String::from),
        outcome: outcome_str.to_string(),
        transfer_count: transfers.len(),
        primitive_kinds,
        strategy: strategy.clone(),
        activation_strength,
        runner_up,
        runner_up_strength,
        margin,
        activated_count: sr.activated.len(),
        composite: sr.composite,
        conservation_warnings,
        status: status.to_string(),
        error: None,
    }
}

fn audit_one_replay(raw: &paralens::engine::RawTransaction) -> AuditRow {
    let (outcome, _gas, _movements, transfers, flow, primitives, semantic, _) =
        run_with_semantic(raw.clone(), None);

    let outcome_str = match outcome {
        paralens::ExecutionOutcome::Success { .. } => "Success",
        paralens::ExecutionOutcome::Reverted { .. } => "Reverted",
    };
    let primitive_kinds: Vec<String> = primitives.iter().map(|p| format!("{:?}", p.kind)).collect();
    let strategy = strategy_display(semantic.semantic_strategy);
    let conservation_warnings = flow.conservation_warnings.len();

    let sr = &semantic.strategy_result;
    let activation_strength = sr.primary.as_ref().map(|a| a.activation_strength);
    let mut sorted_activated: Vec<_> = sr.activated.iter().collect();
    sorted_activated.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
    let runner_up = sorted_activated.get(1).map(|a| format!("{:?}", a.strategy));
    let runner_up_strength = sorted_activated.get(1).map(|a| a.activation_strength);
    let margin = match (activation_strength, runner_up_strength) {
        (Some(p), Some(r)) => Some(p - r),
        _ => None,
    };

    AuditRow {
        hash: format!("0x{}", hex::encode(raw.hash.0)),
        expected: None,
        outcome: outcome_str.to_string(),
        transfer_count: transfers.len(),
        primitive_kinds,
        strategy,
        activation_strength,
        runner_up,
        runner_up_strength,
        margin,
        activated_count: sr.activated.len(),
        composite: sr.composite,
        conservation_warnings,
        status: "OK".to_string(),
        error: None,
    }
}

fn print_report_csv(rows: &[AuditRow]) {
    println!("hash,expected,outcome,transfer_count,primitives,strategy,activation_strength,runner_up,runner_up_strength,margin,activated,composite,conservation_warnings,status,error");
    for r in rows {
        let expected = r.expected.as_deref().unwrap_or("");
        let strategy = r.strategy.as_deref().unwrap_or("");
        let prims = r.primitive_kinds.join(";");
        let error = r.error.as_deref().unwrap_or("");
        let act_str = r
            .activation_strength
            .map(|v| v.to_string())
            .unwrap_or_default();
        let ru = r.runner_up.as_deref().unwrap_or("");
        let ru_str = r
            .runner_up_strength
            .map(|v| v.to_string())
            .unwrap_or_default();
        let margin_str = r.margin.map(|v| v.to_string()).unwrap_or_default();
        println!(
            "{},{},{},{},\"{}\",\"{}\",{},\"{}\",{},{},{},{},{},{},\"{}\"",
            r.hash,
            expected,
            r.outcome,
            r.transfer_count,
            prims,
            strategy,
            act_str,
            ru,
            ru_str,
            margin_str,
            r.activated_count,
            r.composite,
            r.conservation_warnings,
            r.status,
            error
        );
    }
}

fn print_report_human(rows: &[AuditRow]) {
    for r in rows {
        println!("--- {}", r.hash);
        if let Some(exp) = &r.expected {
            println!("  expected: {}", exp);
        }
        println!("  outcome: {}", r.outcome);
        println!("  transfers: {}", r.transfer_count);
        println!("  primitives: {:?}", r.primitive_kinds);
        println!("  strategy: {}", r.strategy.as_deref().unwrap_or("(none)"));
        println!(
            "  activation_strength: {}",
            r.activation_strength
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string())
        );
        println!("  runner_up: {}", r.runner_up.as_deref().unwrap_or("-"));
        println!(
            "  runner_up_strength: {}",
            r.runner_up_strength
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string())
        );
        println!(
            "  margin: {}",
            r.margin
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string())
        );
        println!("  activated: {}", r.activated_count);
        println!("  composite: {}", r.composite);
        println!("  conservation_warnings: {}", r.conservation_warnings);
        println!("  status: {}", r.status);
        if let Some(e) = &r.error {
            println!("  error: {}", e);
        }
        println!();
    }
    let ok = rows.iter().filter(|r| r.status == "OK").count();
    let mismatch = rows.iter().filter(|r| r.status == "MISMATCH").count();
    let err = rows.iter().filter(|r| r.status == "ERROR").count();
    println!("Summary: OK={} MISMATCH={} ERROR={}", ok, mismatch, err);
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let mut args = std::env::args().skip(1);
    let mut input_path: Option<std::path::PathBuf> = None;
    let mut replay_path: Option<std::path::PathBuf> = None;
    let mut report = "human".to_string();

    while let Some(a) = args.next() {
        if a == "--input" {
            if let Some(p) = args.next() {
                input_path = Some(std::path::PathBuf::from(p));
            }
        } else if a == "--replay" {
            if let Some(p) = args.next() {
                replay_path = Some(std::path::PathBuf::from(p));
            }
        } else if a == "--report" {
            if let Some(r) = args.next() {
                report = r;
            }
        }
    }

    if let Some(replay) = replay_path {
        let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
        let path = if replay.is_absolute() {
            replay
        } else {
            std::path::PathBuf::from(manifest).join(replay)
        };
        let txs = replay_fixture_load(&path);
        if txs.is_empty() {
            eprintln!("No transactions loaded from {}", path.display());
            return Ok(());
        }
        eprintln!("Replay audit: {} txs from {}", txs.len(), path.display());
        let mut ok = 0;
        let mut with_warnings = 0;
        for (i, raw) in txs.iter().enumerate() {
            let row = audit_one_replay(raw);
            eprintln!(
                "[{}] {} outcome={} transfers={} primitives={:?} strategy={} strength={} runner_up={} margin={} activated={} composite={} warnings={}",
                i + 1,
                hex::encode(raw.hash.0),
                row.outcome,
                row.transfer_count,
                row.primitive_kinds,
                row.strategy.as_deref().unwrap_or("(none)"),
                row.activation_strength.map(|v| v.to_string()).unwrap_or_else(|| "-".to_string()),
                row.runner_up.as_deref().unwrap_or("-"),
                row.margin.map(|v| v.to_string()).unwrap_or_else(|| "-".to_string()),
                row.activated_count,
                row.composite,
                row.conservation_warnings
            );
            if row.outcome == "Success" && row.conservation_warnings == 0 {
                ok += 1;
            }
            if row.conservation_warnings > 0 {
                with_warnings += 1;
            }
        }
        eprintln!(
            "Summary: {} ok (success, no conservation warnings), {} with conservation warnings",
            ok, with_warnings
        );
        return Ok(());
    }

    let path = match &input_path {
        Some(p) => p.clone(),
        None => {
            let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
            std::path::PathBuf::from(manifest).join("tests/fixtures/replay/audit_hashes.txt")
        }
    };

    let hashes = load_hashes(&path);
    if hashes.is_empty() {
        eprintln!("No hashes in {} (or file missing). Add one hash per line, optional second column = expected strategy.", path.display());
        std::process::exit(1);
    }

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    eprintln!("Audit: {} hashes from {}", hashes.len(), path.display());

    let mut rows = Vec::new();
    for (hash, expected) in &hashes {
        let row = audit_one_fetch(&client, hash, expected.as_deref()).await;
        rows.push(row);
    }

    if report.eq_ignore_ascii_case("csv") {
        print_report_csv(&rows);
    } else {
        print_report_human(&rows);
    }

    Ok(())
}

fn replay_fixture_load(path: &Path) -> Vec<paralens::engine::RawTransaction> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let entries: Vec<ReplayTxSchema> = match serde_json::from_str(&content) {
        Ok(e) => e,
        Err(_) => return vec![],
    };
    entries.iter().map(|r| replay_tx_to_raw(r)).collect()
}

#[derive(serde::Deserialize)]
struct ReplayTxSchema {
    hash: String,
    block_number: u64,
    tx_index: u32,
    from: String,
    to: Option<String>,
    value: String,
    gas_used: String,
    effective_gas_price: String,
    base_fee: Option<String>,
    #[serde(default)]
    miner: Option<String>,
    status: u8,
    logs: Vec<ReplayLogSchema>,
    traces: Vec<ReplayTraceSchema>,
}

#[derive(serde::Deserialize)]
struct ReplayLogSchema {
    address: String,
    topics: Vec<String>,
    data: String,
    log_index: u32,
}

#[derive(serde::Deserialize)]
struct ReplayTraceSchema {
    from: String,
    to: Option<String>,
    value: String,
    trace_address: Vec<u32>,
    error: Option<String>,
    trace_type: Option<String>,
    call_type: Option<String>,
    created_address: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    reward_type: Option<String>,
    #[serde(default)]
    refund_address: Option<String>,
    #[serde(default)]
    balance: Option<String>,
}

fn hex_to_bytes(s: &str) -> Vec<u8> {
    let s = s.trim_start_matches("0x");
    hex::decode(s).unwrap_or_default()
}

fn replay_tx_to_raw(r: &ReplayTxSchema) -> paralens::engine::RawTransaction {
    use alloy_primitives::{Address, B256, U256};
    use paralens::engine::{RawLog, RawTrace, RawTransaction};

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
        })
        .collect();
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
