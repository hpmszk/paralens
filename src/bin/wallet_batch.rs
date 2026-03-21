//! Batch wallet pipeline: fetch all txs for an address (e.g. Vitalik), run full L2→L5 pipeline,
//! and write one NDJSON record per tx to stdout. Requires ENVIO_API_TOKEN.
//!
//! Usage:
//!   cargo run --bin wallet_batch -- [address] [from_block] [to_block_excl]
//!   address       Default: Vitalik (0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045)
//!   from_block    Default: 0
//!   to_block_excl Optional; exclusive end block. Omit for no upper bound.
//!
//! Example (Vitalik, last 1000 blocks — set from_block/to_block_excl to your chain tip minus 1000):
//!   cargo run --bin wallet_batch -- 0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045 21000000 21001000 > out.jsonl

use anyhow::Context;
use hypersync_client::{Client, StreamConfig};
use paralens::{
    classify_transaction,
    engine::ExecutionOutcome,
    ingest::{bundle_from_response, raw_transaction_from_bundle, transaction_hashes_from_response},
    query::wallet_enrichment_query,
    run_with_primitives, TransactionClass, TxContext,
};
use serde::Serialize;
use std::io::Write;
use std::time::Instant;

const VITALIK: &str = "0xd8da6bf26964af9d7eed9e03e53415d37aa96045";
const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";

#[derive(Serialize)]
struct Record {
    tx_hash: String,
    block: Option<u64>,
    status: String,
    gas_used: u64,
    transfer_count: usize,
    primitive_count: usize,
    /// "EconomicStrategy" with topology/outcome/supply, or "SystemOperation" with system_kind.
    transaction_class: String,
    topology: String,
    outcome: String,
    supply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| VITALIK.to_string());
    let from_block: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let to_block_excl: Option<u64> = std::env::args().nth(3).and_then(|s| s.parse().ok());

    let query = wallet_enrichment_query(vec![address.clone()], from_block, to_block_excl)?;
    eprintln!(
        "Fetching txs for {} from_block={} to_block_excl={:?}",
        address, from_block, to_block_excl
    );
    let scan_start = Instant::now();
    let response = client
        .collect(query, StreamConfig::default())
        .await
        .context("hypersync collect (full pagination)")?;
    let fetch_elapsed = scan_start.elapsed();
    let hashes = transaction_hashes_from_response(&response);
    let total_transactions = hashes.len();
    eprintln!(
        "Got {} transactions (fetch took {:.2}s)",
        total_transactions,
        fetch_elapsed.as_secs_f64()
    );

    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    let process_start = Instant::now();
    let mut success_count = 0u64;
    let mut error_count = 0u64;
    let mut panic_count = 0u64;

    for (i, tx_hash) in hashes.iter().enumerate() {
        let bundle = match bundle_from_response(&response, tx_hash) {
            Some(b) => b,
            None => {
                error_count += 1;
                let rec = Record {
                    tx_hash: tx_hash.clone(),
                    block: None,
                    status: "unknown".to_string(),
                    gas_used: 0,
                    transfer_count: 0,
                    primitive_count: 0,
                    transaction_class: "".to_string(),
                    topology: "".to_string(),
                    outcome: "".to_string(),
                    supply: "".to_string(),
                    system_kind: None,
                    error: Some("bundle_from_response: not found".to_string()),
                };
                writeln!(out, "{}", serde_json::to_string(&rec).unwrap_or_default())?;
                if (i + 1) % 100 == 0 {
                    eprintln!("Processed {} / {}", i + 1, total_transactions);
                }
                continue;
            }
        };

        let raw = match raw_transaction_from_bundle(&bundle) {
            Ok(r) => r,
            Err(e) => {
                error_count += 1;
                let rec = Record {
                    tx_hash: tx_hash.clone(),
                    block: bundle.block.number.as_ref().map(|n| u64::from(*n)),
                    status: "?".to_string(),
                    gas_used: 0,
                    transfer_count: 0,
                    primitive_count: 0,
                    transaction_class: "".to_string(),
                    topology: "".to_string(),
                    outcome: "".to_string(),
                    supply: "".to_string(),
                    system_kind: None,
                    error: Some(format!("raw_transaction_from_bundle: {}", e)),
                };
                writeln!(out, "{}", serde_json::to_string(&rec).unwrap_or_default())?;
                if (i + 1) % 100 == 0 {
                    eprintln!("Processed {} / {}", i + 1, total_transactions);
                }
                continue;
            }
        };

        let block_opt = bundle.block.number.as_ref().map(|n| u64::from(*n));
        let tx_hash_owned = tx_hash.clone();

        let is_contract_creation = raw.to.is_none();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (outcome, gas, _movements, transfers, flow, primitives) =
                run_with_primitives(raw, None);
            let class = classify_transaction(TxContext {
                transfers: &transfers,
                primitives: &primitives,
                deltas: &flow,
                is_contract_creation,
            });
            let status = match &outcome {
                ExecutionOutcome::Success { .. } => "Success",
                ExecutionOutcome::Reverted { .. } => "Reverted",
            };
            let gas_used_u64: u64 = gas.gas_used.try_into().unwrap_or(u64::MAX);
            let (transaction_class, topology, outcome, supply, system_kind) = match &class {
                TransactionClass::EconomicStrategy(s) => (
                    "EconomicStrategy".to_string(),
                    format!("{:?}", s.topology),
                    format!("{:?}", s.outcome),
                    format!("{:?}", s.supply),
                    None as Option<String>,
                ),
                TransactionClass::SystemOperation(k) => (
                    "SystemOperation".to_string(),
                    "".to_string(),
                    "".to_string(),
                    "".to_string(),
                    Some(format!("{:?}", k)),
                ),
            };
            (
                status.to_string(),
                gas_used_u64,
                transfers.len(),
                primitives.len(),
                transaction_class,
                topology,
                outcome,
                supply,
                system_kind,
                None as Option<String>,
            )
        }));

        let rec = match result {
            Ok((
                status,
                gas_used,
                transfer_count,
                primitive_count,
                transaction_class,
                topology,
                outcome,
                supply,
                system_kind,
                _,
            )) => Record {
                tx_hash: tx_hash_owned,
                block: block_opt,
                status,
                gas_used,
                transfer_count,
                primitive_count,
                transaction_class,
                topology,
                outcome,
                supply,
                system_kind,
                error: None,
            },
            Err(_) => Record {
                tx_hash: tx_hash_owned,
                block: block_opt,
                status: "panic".to_string(),
                gas_used: 0,
                transfer_count: 0,
                primitive_count: 0,
                transaction_class: "".to_string(),
                topology: "".to_string(),
                outcome: "".to_string(),
                supply: "".to_string(),
                system_kind: None,
                error: Some("pipeline panic (e.g. validate_primitive_deltas)".to_string()),
            },
        };
        if rec.status == "panic" {
            panic_count += 1;
        } else if rec.error.is_some() {
            error_count += 1;
        } else {
            success_count += 1;
        }
        writeln!(out, "{}", serde_json::to_string(&rec).unwrap_or_default())?;

        if (i + 1) % 100 == 0 {
            eprintln!("Processed {} / {}", i + 1, total_transactions);
        }
    }

    let process_elapsed = process_start.elapsed();
    let total_elapsed = scan_start.elapsed();
    let txs_per_sec = if process_elapsed.as_secs_f64() > 0.0 {
        total_transactions as f64 / process_elapsed.as_secs_f64()
    } else {
        0.0
    };

    eprintln!("---");
    eprintln!("Scan complete.");
    eprintln!("  total_transactions:  {}", total_transactions);
    eprintln!("  fetch_duration_sec:  {:.2}", fetch_elapsed.as_secs_f64());
    eprintln!(
        "  process_duration_sec: {:.2}",
        process_elapsed.as_secs_f64()
    );
    eprintln!("  total_duration_sec:  {:.2}", total_elapsed.as_secs_f64());
    eprintln!("  success:  {}", success_count);
    eprintln!("  error:    {}", error_count);
    eprintln!("  panic:    {}", panic_count);
    eprintln!("  txs_per_sec: {:.1}", txs_per_sec);
    eprintln!("---");
    eprintln!("{} NDJSON records written to stdout.", total_transactions);
    Ok(())
}
