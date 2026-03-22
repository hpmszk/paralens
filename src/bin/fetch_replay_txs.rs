//! Fetch transactions from HyperSync and write replay fixture (Level 4 mainnet replay).
//!
//! Usage:
//!   cargo run --bin fetch_replay_txs -- --output tests/fixtures/replay/txs.json 0xHASH1 0xHASH2 ...
//!   cargo run --bin fetch_replay_txs -- --input hashes.txt --output tests/fixtures/replay/txs.json
//!
//! Requires ENVIO_API_TOKEN. Optional: HYPERSYNC_URL (default https://eth-traces.hypersync.xyz).

use alloy_primitives::U256;
use paralens::engine::RawTransaction;
use serde::Serialize;
use std::path::PathBuf;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    miner: Option<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reward_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refund_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    balance: Option<String>,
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
        miner: raw.miner.as_ref().map(|a| to_hex_20(&a.0)),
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
                author: t.author.as_ref().map(|a| to_hex_20(&a.0)),
                reward_type: t.reward_type.clone(),
                refund_address: t.refund_address.as_ref().map(|a| to_hex_20(&a.0)),
                balance: t.balance.as_ref().map(u256_hex),
            })
            .collect(),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL")
        .unwrap_or_else(|_| "https://eth-traces.hypersync.xyz".to_string());
    let client = hypersync_client::Client::builder()
        .url(&url)
        .api_token(api_token)
        .build()?;

    let mut args = std::env::args().skip(1);
    let mut output = PathBuf::from("tests/fixtures/replay/txs.json");
    let mut hashes: Vec<String> = Vec::new();

    while let Some(a) = args.next() {
        if a == "--output" {
            if let Some(p) = args.next() {
                output = PathBuf::from(p);
            }
        } else if a == "--input" {
            if let Some(p) = args.next() {
                let s = std::fs::read_to_string(&p)?;
                for line in s.lines() {
                    let line = line.trim().trim_start_matches("0x");
                    if !line.is_empty() && line.len() >= 64 {
                        hashes.push(format!("0x{}", line));
                    }
                }
            }
        } else if a.starts_with("0x") && a.len() >= 66 {
            hashes.push(a);
        }
    }

    if hashes.is_empty() {
        eprintln!("Usage: fetch_replay_txs [--output path] [--input hashes.txt] 0xHASH ...");
        std::process::exit(1);
    }

    let mut txs: Vec<ReplayTxOut> = Vec::new();
    for (i, tx_hash) in hashes.iter().enumerate() {
        let query = paralens::query::transaction_by_hash_query(tx_hash)?;
        let response = client.get(&query).await?;
        let bundle = match paralens::ingest::bundle_from_response(&response, tx_hash) {
            Some(b) => b,
            None => {
                eprintln!("Tx {} not in response, skip", tx_hash);
                continue;
            }
        };
        let raw = paralens::ingest::raw_transaction_from_bundle(&bundle)?;
        txs.push(raw_to_replay(&raw));
        if (i + 1) % 100 == 0 {
            eprintln!("Fetched {} txs...", i + 1);
        }
    }

    std::fs::create_dir_all(output.parent().unwrap_or(std::path::Path::new(".")))?;
    let f = std::fs::File::create(&output)?;
    serde_json::to_writer_pretty(f, &txs)?;
    eprintln!("Wrote {} txs to {}", txs.len(), output.display());
    Ok(())
}
