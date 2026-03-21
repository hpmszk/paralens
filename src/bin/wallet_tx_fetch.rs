//! Standalone binary: fetch all HyperSync transactions where a wallet is `from` or `to`.
//! Does not run the paralens L2–L7 pipeline — only lists tx hashes and reports timing.
//!
//! Same query shape as `wallet_batch` / `wallet_enrichment_query` in `paralens::query`.
//!
//! Usage:
//!   cargo run --bin wallet_tx_fetch -- <address>
//!   cargo run --bin wallet_tx_fetch -- --json <address>
//!
//! Only `<address>` is required. By default the query is **full history**: from block `0`
//! through the chain tip (no upper bound). Optional `--from-block` / `--to-block-excl`
//! limit the range if you need a slice.
//!
//! **Pagination:** a single HyperSync `get()` returns only one chunk; `next_block` continues
//! the range. This binary uses `Client::collect()` so the scan runs to completion (same idea
//! as Envio’s streaming). Without that, counts look tiny vs Etherscan.
//!
//! **Etherscan:** the main “Transactions” tab is closest to this (L1 txs where the address is
//! `from` or `to`). ERC-20 / internal-tx tabs are separate and can inflate totals if added.
//!
//! Environment:
//!   ENVIO_API_TOKEN (required)
//!   HYPERSYNC_URL   (optional; default Ethereum traces endpoint)

use anyhow::Context;
use hypersync_client::{Client, StreamConfig};
use paralens::{
    ingest::transaction_hashes_from_response,
    query::wallet_enrichment_query,
};
use serde::Serialize;
use std::collections::HashSet;
use std::time::Instant;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";

#[derive(Debug, Serialize)]
struct Timings {
    /// Wall time for the full HyperSync `collect` (all paginated chunks).
    hypersync_collect_wall_ms: u64,
    /// Sum of `total_execution_time` reported by HyperSync per chunk (server-side work).
    hypersync_server_time_ms: u64,
    dedupe_sort_ms: u64,
    total_ms: u64,
}

#[derive(Debug, Serialize)]
struct JsonReport {
    address: String,
    network: String,
    from_block: u64,
    to_block_excl: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archive_height: Option<u64>,
    unique_transaction_count: usize,
    transaction_hashes: Vec<String>,
    timings: Timings,
}

fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

fn normalize_address(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.starts_with("0x") {
        s
    } else {
        format!("0x{s}")
    }
}

fn print_usage() {
    eprintln!(
        "\
wallet_tx_fetch — list transaction hashes for an address (outgoing + incoming).

Typical use (full wallet history — only the address):
  wallet_tx_fetch <address>
  wallet_tx_fetch --json <address>

Optional block window:
  --from-block <n>       Inclusive start (default: 0)
  --to-block-excl <n>    Exclusive end (default: chain tip)

Flags: --json

Environment: ENVIO_API_TOKEN (required), HYPERSYNC_URL (optional)
"
    );
}

struct Cli {
    json_out: bool,
    address: String,
    from_block: u64,
    to_block_excl: Option<u64>,
}

fn parse_cli() -> anyhow::Result<Option<Cli>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return Ok(None);
    }

    let mut json_out = false;
    let mut from_block: u64 = 0;
    let mut to_block_excl: Option<u64> = None;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json_out = true;
                i += 1;
            }
            "--from-block" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--from-block requires a number"))?;
                from_block = v.parse().map_err(|_| {
                    anyhow::anyhow!("--from-block: expected unsigned integer, got {v:?}")
                })?;
                i += 2;
            }
            "--to-block-excl" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--to-block-excl requires a number"))?;
                let n: u64 = v.parse().map_err(|_| {
                    anyhow::anyhow!("--to-block-excl: expected unsigned integer, got {v:?}")
                })?;
                to_block_excl = Some(n);
                i += 2;
            }
            a if a.starts_with('-') => {
                anyhow::bail!("unknown option {a:?} (try --help)");
            }
            _ => {
                positionals.push(args[i].clone());
                i += 1;
            }
        }
    }

    let address_raw = positionals
        .first()
        .ok_or_else(|| anyhow::anyhow!("missing <address> (try --help)"))?;
    if positionals.len() > 1 {
        anyhow::bail!(
            "too many arguments: {:?} — pass only the wallet address; use --from-block / --to-block-excl to limit blocks",
            &positionals[1..]
        );
    }

    Ok(Some(Cli {
        json_out,
        address: normalize_address(address_raw),
        from_block,
        to_block_excl,
    }))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    env_logger::init();

    let Some(cli) = parse_cli()? else {
        return Ok(());
    };

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let query = wallet_enrichment_query(
        vec![cli.address.clone()],
        cli.from_block,
        cli.to_block_excl,
    )?;

    if !cli.json_out {
        eprintln!(
            "wallet_tx_fetch: address={} from_block={} to_block_excl={:?} (HyperSync collect until complete)",
            cli.address, cli.from_block, cli.to_block_excl
        );
    }

    let overall = Instant::now();

    let t_hs = Instant::now();
    let response = client
        .collect(query, StreamConfig::default())
        .await
        .context("hypersync collect (paginated scan to end of range)")?;
    let hypersync_wall_ms = elapsed_ms(t_hs);
    let hypersync_server_ms = response.total_execution_time;

    let t_post = Instant::now();
    let raw = transaction_hashes_from_response(&response);
    let mut seen = HashSet::with_capacity(raw.len());
    let mut hashes: Vec<String> = Vec::new();
    for h in raw {
        if seen.insert(h.clone()) {
            println!("{}",h);
            hashes.push(h);
        }
    }
    hashes.sort();
    let dedupe_sort_ms = elapsed_ms(t_post);
    let total_ms = elapsed_ms(overall);

    let timings = Timings {
        hypersync_collect_wall_ms: hypersync_wall_ms,
        hypersync_server_time_ms: hypersync_server_ms,
        dedupe_sort_ms,
        total_ms,
    };

    if cli.json_out {
        let report = JsonReport {
            address: cli.address,
            network: url,
            from_block: cli.from_block,
            to_block_excl: cli.to_block_excl,
            archive_height: response.archive_height,
            unique_transaction_count: hashes.len(),
            transaction_hashes: hashes,
            timings,
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for h in &hashes {
            println!("{h}");
        }
        eprintln!(
            "wallet_tx_fetch: {} unique tx hashes | hypersync wall {} ms (server {} ms) | dedupe+sort {} ms | total {} ms",
            hashes.len(),
            timings.hypersync_collect_wall_ms,
            timings.hypersync_server_time_ms,
            timings.dedupe_sort_ms,
            timings.total_ms,
        );
    }

    Ok(())
}
