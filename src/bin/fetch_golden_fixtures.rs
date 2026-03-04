//! Fetch ground-truth fixtures from HyperSync for production validation.
//!
//! Reads golden_txs.csv (hand-verified tx hashes with expected strategies),
//! fetches each from HyperSync, runs the full pipeline to pre-validate,
//! and writes replay-compatible JSON fixtures with expected strategies embedded.
//!
//! Usage:
//!   cargo run --bin fetch_golden_fixtures
//!   cargo run --bin fetch_golden_fixtures -- --input tests/fixtures/e2e/golden_txs.csv --output tests/fixtures/e2e/golden.json
//!
//! Requires ENVIO_API_TOKEN.

use alloy_primitives::U256;
use hypersync_client::Client;
use paralens::engine::RawTransaction;
use paralens::ingest;
use paralens::query::transaction_by_hash_query;
use serde::Serialize;
use std::path::PathBuf;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";

#[derive(Debug, Clone)]
struct GoldenEntry {
    tx_hash: String,
    expected_strategy: String,
    protocol: String,
    description: String,
}

#[derive(Serialize)]
struct GoldenFixture {
    tx_hash: String,
    expected_strategy: String,
    protocol: String,
    description: String,
    actual_strategy: Option<String>,
    activation_strength: Option<i32>,
    runner_up: Option<String>,
    margin: Option<i32>,
    match_status: String,
    tx: ReplayTxOut,
}

#[derive(Serialize)]
struct ReplayTxOut {
    hash: String,
    block_number: u64,
    tx_index: u32,
    from: String,
    to: Option<String>,
    value: String,
    gas_used: String,
    effective_gas_price: String,
    base_fee: Option<String>,
    status: u8,
    logs: Vec<ReplayLogOut>,
    traces: Vec<ReplayTraceOut>,
}

#[derive(Serialize)]
struct ReplayLogOut {
    address: String,
    topics: Vec<String>,
    data: String,
    log_index: u32,
}

#[derive(Serialize)]
struct ReplayTraceOut {
    from: String,
    to: Option<String>,
    value: String,
    trace_address: Vec<u32>,
    error: Option<String>,
    trace_type: Option<String>,
    call_type: Option<String>,
    created_address: Option<String>,
}

fn to_hex_32(b: &[u8; 32]) -> String {
    format!("0x{}", hex::encode(b))
}

fn to_hex_20(b: &[u8; 20]) -> String {
    format!("0x{}", hex::encode(b))
}

fn u256_hex(u: &U256) -> String {
    if *u == U256::ZERO {
        return "0".to_string();
    }
    format!("0x{:x}", u)
}

fn raw_to_replay(raw: &RawTransaction) -> ReplayTxOut {
    ReplayTxOut {
        hash: to_hex_32(&raw.hash.0),
        block_number: raw.block_number,
        tx_index: raw.tx_index,
        from: to_hex_20(&raw.from.0),
        to: raw.to.as_ref().map(|a| to_hex_20(&a.0)),
        value: u256_hex(&raw.value),
        gas_used: u256_hex(&raw.gas_used),
        effective_gas_price: u256_hex(&raw.effective_gas_price),
        base_fee: raw.base_fee.as_ref().map(u256_hex),
        status: raw.status,
        logs: raw
            .logs
            .iter()
            .map(|l| ReplayLogOut {
                address: to_hex_20(&l.address.0),
                topics: l.topics.iter().map(|t| to_hex_32(t)).collect(),
                data: format!("0x{}", hex::encode(&l.data)),
                log_index: l.log_index,
            })
            .collect(),
        traces: raw
            .traces
            .iter()
            .map(|t| ReplayTraceOut {
                from: to_hex_20(&t.from.0),
                to: t.to.as_ref().map(|a| to_hex_20(&a.0)),
                value: u256_hex(&t.value),
                trace_address: t.trace_address.clone(),
                error: t.error.clone(),
                trace_type: t.trace_type.clone(),
                call_type: t.call_type.clone(),
                created_address: t.created_address.as_ref().map(|a| to_hex_20(&a.0)),
            })
            .collect(),
    }
}

fn load_golden_csv(path: &std::path::Path) -> Vec<GoldenEntry> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Cannot read {}: {}", path.display(), e);
            return vec![];
        }
    };
    let mut entries = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.splitn(4, ',').collect();
        if parts.len() < 2 {
            continue;
        }
        let tx_hash = parts[0].trim().to_string();
        if tx_hash.len() < 66 {
            continue;
        }
        entries.push(GoldenEntry {
            tx_hash,
            expected_strategy: parts[1].trim().to_string(),
            protocol: parts.get(2).map(|s| s.trim().to_string()).unwrap_or_default(),
            description: parts.get(3).map(|s| s.trim().to_string()).unwrap_or_default(),
        });
    }
    entries
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder()
        .url(&url)
        .api_token(api_token)
        .build()?;

    let mut args = std::env::args().skip(1);
    let mut input = PathBuf::from("tests/fixtures/e2e/golden_txs.csv");
    let mut output = PathBuf::from("tests/fixtures/e2e/golden.json");

    while let Some(a) = args.next() {
        match a.as_str() {
            "--input" => {
                if let Some(p) = args.next() {
                    input = PathBuf::from(p);
                }
            }
            "--output" => {
                if let Some(p) = args.next() {
                    output = PathBuf::from(p);
                }
            }
            _ => {}
        }
    }

    let entries = load_golden_csv(&input);
    if entries.is_empty() {
        eprintln!("No entries in {}", input.display());
        std::process::exit(1);
    }

    eprintln!(
        "Fetching {} golden transactions from {}",
        entries.len(),
        input.display()
    );

    let mut fixtures: Vec<GoldenFixture> = Vec::new();
    let mut exact_match = 0;
    let mut mismatch = 0;
    let mut fetch_error = 0;

    for (i, entry) in entries.iter().enumerate() {
        eprint!("[{}/{}] {} ... ", i + 1, entries.len(), entry.tx_hash);

        let query = match transaction_by_hash_query(&entry.tx_hash) {
            Ok(q) => q,
            Err(e) => {
                eprintln!("query error: {}", e);
                fetch_error += 1;
                continue;
            }
        };

        let response = match client.get(&query).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("fetch error: {}", e);
                fetch_error += 1;
                continue;
            }
        };

        let bundle = match ingest::bundle_from_response(&response, &entry.tx_hash) {
            Some(b) => b,
            None => {
                eprintln!("not found in response");
                fetch_error += 1;
                continue;
            }
        };

        let raw = match ingest::raw_transaction_from_bundle(&bundle) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("boundary error: {}", e);
                fetch_error += 1;
                continue;
            }
        };

        let (_, _, _, transfers, _, _, semantic) =
            paralens::run_with_semantic(raw.clone(), None);

        let actual = semantic
            .semantic_strategy
            .map(|s| format!("{:?}", s));
        let actual_str = actual.as_deref().unwrap_or("None");

        let sr = &semantic.strategy_result;
        let activation_strength = sr.primary.as_ref().map(|a| a.activation_strength);
        let mut sorted: Vec<_> = sr.activated.iter().collect();
        sorted.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
        let runner_up = sorted.get(1).map(|a| format!("{:?}", a.strategy));
        let runner_up_strength = sorted.get(1).map(|a| a.activation_strength);
        let margin = match (activation_strength, runner_up_strength) {
            (Some(p), Some(r)) => Some(p - r),
            _ => None,
        };

        let status = if actual_str == entry.expected_strategy {
            exact_match += 1;
            "MATCH"
        } else {
            mismatch += 1;
            "MISMATCH"
        };

        eprintln!(
            "{} expected={} actual={} strength={} transfers={}",
            status,
            entry.expected_strategy,
            actual_str,
            activation_strength
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string()),
            transfers.len()
        );

        fixtures.push(GoldenFixture {
            tx_hash: entry.tx_hash.clone(),
            expected_strategy: entry.expected_strategy.clone(),
            protocol: entry.protocol.clone(),
            description: entry.description.clone(),
            actual_strategy: actual.clone(),
            activation_strength,
            runner_up: runner_up.clone(),
            margin,
            match_status: status.to_string(),
            tx: raw_to_replay(&raw),
        });
    }

    std::fs::create_dir_all(output.parent().unwrap_or(std::path::Path::new(".")))?;
    let f = std::fs::File::create(&output)?;
    serde_json::to_writer_pretty(f, &fixtures)?;

    eprintln!("\n=== Golden Fixture Report ===");
    eprintln!("  Total:       {}", fixtures.len());
    eprintln!("  MATCH:       {}", exact_match);
    eprintln!("  MISMATCH:    {}", mismatch);
    eprintln!("  FETCH_ERROR: {}", fetch_error);
    let accuracy = if !fixtures.is_empty() {
        exact_match as f64 / fixtures.len() as f64 * 100.0
    } else {
        0.0
    };
    eprintln!("  Accuracy:    {:.1}%", accuracy);

    if mismatch > 0 {
        eprintln!("\n--- Mismatches ---");
        for f in &fixtures {
            if f.match_status == "MISMATCH" {
                eprintln!(
                    "  {} expected={} actual={} strength={} runner_up={} margin={}",
                    f.tx_hash,
                    f.expected_strategy,
                    f.actual_strategy.as_deref().unwrap_or("None"),
                    f.activation_strength
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    f.runner_up.as_deref().unwrap_or("-"),
                    f.margin
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                );
            }
        }
    }

    eprintln!("\nWrote {} fixtures to {}", fixtures.len(), output.display());

    if mismatch > 0 {
        std::process::exit(1);
    }

    Ok(())
}
