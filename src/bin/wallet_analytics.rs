//! Full wallet analytics export: HyperSync **collect** (full pagination) + per-transaction
//! L5/L6 classification, optional L7 PnL (`ETH_RPC_URL`), and tiered **product API** JSON when
//! validation succeeds. Writes one analytics-ready JSON document.
//!
//! Usage:
//!   cargo run --bin wallet_analytics -- <address> -o report.json
//!
//! Options: `--from-block`, `--to-block-excl`, `--registry`, `--no-product`, `--max-txs N`,
//! `--jobs`, `--hs-concurrency`
//!
//! Environment: `ENVIO_API_TOKEN`, optional `HYPERSYNC_URL`, optional `ETH_RPC_URL` (enables PnL).

use alloy_primitives::Address;
use anyhow::Context;
use chrono::{SecondsFormat, Utc};
use hypersync_client::{Client, QueryResponse, StreamConfig};
use hypersync_format::Quantity;
use paralens::{
    build_product_response,
    classify_transaction,
    ingest::{bundle_from_response, raw_transaction_from_bundle, transaction_hashes_from_response},
    pnl::compute_pnl,
    query::wallet_enrichment_query,
    run_with_semantic,
    FundingStrategy, JsonProtocolRegistry, LayeredPriceResolver, ProductTxResponse,
    SemanticStrategy, TransactionClass, TxContext,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::BufWriter;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

const SCHEMA_VERSION: u32 = 1;
const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const DEFAULT_REGISTRY: &str = "config/protocol_registry.json";

// ---------------------------------------------------------------------------
// JSON document model (analytics-oriented, stable keys)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
struct TimingsMs {
    hypersync_collect_wall: u64,
    hypersync_server: u64,
    classification_wall: u64,
    total_wall: u64,
}

#[derive(Debug, Serialize)]
struct ReportMeta {
    schema_version: u32,
    generated_at_iso: String,
    wallet_address: String,
    chain: String,
    hypersync_url: String,
    from_block: u64,
    to_block_excl: Option<u64>,
    archive_height: Option<u64>,
    registry_path: String,
    pnl_enabled: bool,
    include_product: bool,
    timings_ms: TimingsMs,
}

#[derive(Debug, Default, Serialize)]
struct WalletAggregates {
    transaction_count: usize,
    pipeline_ok: u64,
    pipeline_panic: u64,
    pipeline_ingest_error: u64,
    execution_success: u64,
    execution_failed: u64,
    wallet_initiated_txs: u64,
    wallet_not_initiator: u64,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_l5_topology: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_l6_primary_scorer: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_product_tx_type: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_product_intent: BTreeMap<String, u64>,
    product_build_ok: u64,
    product_build_err: u64,
    block_number_min: Option<u64>,
    block_number_max: Option<u64>,
}

fn serialize_btree_map_u64<S>(m: &BTreeMap<String, u64>, ser: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    use serde::ser::SerializeMap;
    let mut map = ser.serialize_map(Some(m.len()))?;
    for (k, v) in m {
        map.serialize_entry(k, v)?;
    }
    map.end()
}

/// Per-tx row: compact engine facts + optional full product envelope.
#[derive(Debug, Serialize)]
struct WalletTxRecord {
    tx_hash: String,
    block_number: Option<u64>,
    block_timestamp: Option<u64>,
    transaction_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ingest_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pipeline_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    product_error: Option<String>,

    execution_success: bool,
    gas_used: u64,

    wallet_is_initiator: bool,

    l5_root_class: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    l5_topology: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    l5_outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    l5_supply_effect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    l5_system_kind: Option<String>,

    l6_primitive: String,
    l6_initiator: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    l6_semantic_strategy_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    l6_primary_scorer_strategy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    l6_primary_scorer_score: Option<i32>,
    l6_composite: bool,
    l6_composite_complexity: String,
    l6_core_strategy: String,
    l6_funding_strategy: String,
    l6_capital_source: String,
    l6_debt_lifecycle: String,
    l6_route_len: usize,
    l6_activated_strategy_count: usize,
    l6_counterparty_count: usize,
    l6_value_conserved: bool,
    l6_capital_cycle: bool,

    transfer_count: usize,
    primitive_count: usize,
    execution_graph_largest_component: u32,

    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_net_balance_change_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_realized_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_gas_cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_execution_pnl_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_flash_loan_fees_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_is_closed_cycle: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_valuation_confidence_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_valuation_warnings: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pnl_proposer_payment_usd: Option<f64>,

    #[serde(skip_serializing_if = "Option::is_none")]
    product: Option<ProductTxResponse>,
}

#[derive(Debug, Serialize)]
struct WalletAnalyticsSummary {
    meta: ReportMeta,
    aggregates: WalletAggregates,
    transactions_count: usize,
    transactions_ndjson_path: String,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn quantity_to_u64(q: &Quantity) -> u64 {
    let b = q.as_ref();
    if b.is_empty() {
        return 0;
    }
    let take = b.len().min(8);
    let start = b.len() - take;
    let mut arr = [0u8; 8];
    arr[8 - take..].copy_from_slice(&b[start..]);
    u64::from_be_bytes(arr)
}

fn addr_hex(a: &Address) -> String {
    format!("0x{}", hex::encode(a.as_slice()))
}

fn funding_label(f: &FundingStrategy) -> &'static str {
    match f {
        FundingStrategy::None => "None",
        FundingStrategy::FlashLoan { .. } => "FlashLoan",
        FundingStrategy::PreFunded => "PreFunded",
        FundingStrategy::Mixed => "Mixed",
    }
}

fn semantic_strategy_str(s: SemanticStrategy) -> String {
    format!("{s}")
}

fn update_range(agg: &mut WalletAggregates, block: Option<u64>) {
    let Some(b) = block else { return };
    agg.block_number_min = Some(match agg.block_number_min {
        Some(m) => m.min(b),
        None => b,
    });
    agg.block_number_max = Some(match agg.block_number_max {
        Some(m) => m.max(b),
        None => b,
    });
}

fn bump(map: &mut BTreeMap<String, u64>, key: String) {
    *map.entry(key).or_insert(0) += 1;
}

/// Update running aggregates from one classified row (same rules as sequential path).
fn merge_tx_into_aggregates(cli: &Cli, aggregates: &mut WalletAggregates, rec: &WalletTxRecord) {
    if rec.pipeline_error.is_none() && rec.ingest_error.is_none() {
        aggregates.pipeline_ok += 1;
    } else if rec
        .pipeline_error
        .as_deref()
        .is_some_and(|s| s.contains("panic"))
    {
        aggregates.pipeline_panic += 1;
    } else if rec.ingest_error.is_some() {
        aggregates.pipeline_ingest_error += 1;
    }

    if rec.execution_success {
        aggregates.execution_success += 1;
    } else if rec.pipeline_error.is_none() && rec.ingest_error.is_none() {
        aggregates.execution_failed += 1;
    }

    if rec.wallet_is_initiator {
        aggregates.wallet_initiated_txs += 1;
    } else if rec.ingest_error.is_none() && rec.pipeline_error.is_none() {
        aggregates.wallet_not_initiator += 1;
    }

    if let Some(ref t) = rec.l5_topology {
        bump(&mut aggregates.by_l5_topology, t.clone());
    }
    if let Some(ref s) = rec.l6_primary_scorer_strategy {
        bump(&mut aggregates.by_l6_primary_scorer, s.clone());
    } else {
        bump(
            &mut aggregates.by_l6_primary_scorer,
            "(no_primary)".to_string(),
        );
    }

    if let Some(ref p) = rec.product {
        bump(
            &mut aggregates.by_product_tx_type,
            format!("{:?}", p.tx_type),
        );
        bump(
            &mut aggregates.by_product_intent,
            format!("{:?}", p.intent),
        );
        aggregates.product_build_ok += 1;
    } else if cli.include_product && rec.ingest_error.is_none() && rec.pipeline_error.is_none() {
        aggregates.product_build_err += 1;
    }

    update_range(aggregates, rec.block_number);
}

fn default_classification_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(4, 32))
        .unwrap_or(8)
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

struct Cli {
    address: String,
    output: PathBuf,
    from_block: u64,
    to_block_excl: Option<u64>,
    registry_path: PathBuf,
    include_product: bool,
    max_txs: Option<usize>,
    debug_hash: Option<String>,
    log_every: usize,
    /// Concurrent tx pipelines per HyperSync chunk.
    jobs: usize,
    /// HyperSync stream parallel range fetches.
    hs_concurrency: u32,
}

fn print_usage() {
    eprintln!(
        "\
wallet_analytics — full wallet scan + L5/L6 (+ optional L7) + product JSON export.

Usage:
  wallet_analytics <address> -o <file.json> [options]

Options:
  -o, --output <path>     Output JSON path (required)
  --from-block <n>        Inclusive start block (default: 0)
  --to-block-excl <n>     Exclusive end block (default: chain tip)
  --registry <path>       Protocol registry JSON (default: {DEFAULT_REGISTRY})
  --no-product            Omit ProductTxResponse (smaller files; keep compact fields only)
  --max-txs <n>           Stop after N transactions (debug / sampling)
  --debug-hash <hash>    Enable verbose per-step logs for one tx hash
  --log-every <n>        Progress log interval (default: 50)
  --jobs <n>             Concurrent pipelines per chunk (default: host CPUs, clamped 4–32)
  --hs-concurrency <n>   HyperSync stream parallel fetches (default: 6)

Environment:
  ENVIO_API_TOKEN   Required
  HYPERSYNC_URL     Optional
  ETH_RPC_URL       Optional — enables L7 PnL fields
"
    );
}

fn parse_cli() -> anyhow::Result<Option<Cli>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return Ok(None);
    }

    let mut output: Option<PathBuf> = None;
    let mut from_block: u64 = 0;
    let mut to_block_excl: Option<u64> = None;
    let mut registry_path = PathBuf::from(DEFAULT_REGISTRY);
    let mut include_product = true;
    let mut max_txs: Option<usize> = None;
    let mut debug_hash: Option<String> = None;
    let mut log_every: usize = 50;
    let mut jobs: Option<usize> = None;
    let mut hs_concurrency: Option<u32> = None;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("-o requires a path"))?;
                output = Some(PathBuf::from(p));
                i += 2;
            }
            "--from-block" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--from-block requires a number"))?;
                from_block = v
                    .parse()
                    .map_err(|_| anyhow::anyhow!("--from-block: invalid integer"))?;
                i += 2;
            }
            "--to-block-excl" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--to-block-excl requires a number"))?;
                let n: u64 = v
                    .parse()
                    .map_err(|_| anyhow::anyhow!("--to-block-excl: invalid integer"))?;
                to_block_excl = Some(n);
                i += 2;
            }
            "--registry" => {
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--registry requires a path"))?;
                registry_path = PathBuf::from(p);
                i += 2;
            }
            "--no-product" => {
                include_product = false;
                i += 1;
            }
            "--max-txs" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--max-txs requires a number"))?;
                max_txs = Some(
                    v.parse()
                        .map_err(|_| anyhow::anyhow!("--max-txs: invalid integer"))?,
                );
                i += 2;
            }
            "--debug-hash" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--debug-hash requires a tx hash"))?;
                let s = v.trim().to_lowercase();
                if s.starts_with("0x") {
                    debug_hash = Some(s);
                } else {
                    debug_hash = Some(format!("0x{s}"));
                }
                i += 2;
            }
            "--log-every" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--log-every requires a number"))?;
                log_every = v
                    .parse()
                    .map_err(|_| anyhow::anyhow!("--log-every: invalid integer"))?;
                i += 2;
            }
            "--jobs" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--jobs requires a number"))?;
                let n: usize = v
                    .parse()
                    .map_err(|_| anyhow::anyhow!("--jobs: invalid integer"))?;
                if n < 1 {
                    anyhow::bail!("--jobs must be >= 1");
                }
                jobs = Some(n);
                i += 2;
            }
            "--hs-concurrency" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--hs-concurrency requires a number"))?;
                let n: u32 = v
                    .parse()
                    .map_err(|_| anyhow::anyhow!("--hs-concurrency: invalid integer"))?;
                if n < 1 {
                    anyhow::bail!("--hs-concurrency must be >= 1");
                }
                hs_concurrency = Some(n);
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
        .ok_or_else(|| anyhow::anyhow!("missing <address>"))?;
    if positionals.len() > 1 {
        anyhow::bail!("unexpected extra arguments: {:?}", &positionals[1..]);
    }

    let output = output.ok_or_else(|| anyhow::anyhow!("missing -o/--output <file.json>"))?;

    let address = {
        let s = address_raw.trim().to_lowercase();
        if s.starts_with("0x") {
            s
        } else {
            format!("0x{s}")
        }
    };

    Ok(Some(Cli {
        address,
        output,
        from_block,
        to_block_excl,
        registry_path,
        include_product,
        max_txs,
        debug_hash,
        log_every,
        jobs: jobs.unwrap_or_else(default_classification_jobs),
        hs_concurrency: hs_concurrency.unwrap_or(6),
    }))
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    env_logger::init();

    let Some(cli) = parse_cli()? else {
        return Ok(());
    };

    let wallet_addr: Address = cli
        .address
        .parse()
        .map_err(|e| anyhow::anyhow!("invalid wallet address: {e}"))?;

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    // The default HyperSync client timeout (30s) is too aggressive for long wallet scans.
    // Increasing it reduces mid-stream timeouts and lets smaller batches finish.
    let client = Client::builder()
        .url(&url)
        .api_token(api_token)
        .http_req_timeout_millis(120_000)
        .build()?;

    let eth_rpc_url = std::env::var("ETH_RPC_URL")
        .ok()
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));

    let labels_fallback_path = {
        let local = PathBuf::from("labels.csv");
        if local.exists() {
            Some(local)
        } else {
            cli.registry_path
                .parent()
                .and_then(|p| p.parent())
                .map(|p| p.join("labels.csv"))
                .filter(|p| p.exists())
        }
    };
    let registry = Arc::new(
        JsonProtocolRegistry::load_from_path_with_labels(
            &cli.registry_path,
            labels_fallback_path.as_ref(),
        )
        .map_err(|e| {
            anyhow::anyhow!(
                "load protocol registry from {:?} (cwd matters; use --registry): {e}",
                cli.registry_path
            )
        })?,
    );

    let price_resolver: Option<Arc<LayeredPriceResolver>> =
        eth_rpc_url
            .as_ref()
            .map(|url| Arc::new(LayeredPriceResolver::new(url.as_str())));

    let query = wallet_enrichment_query(
        vec![cli.address.clone()],
        cli.from_block,
        cli.to_block_excl,
    )?;

    eprintln!(
        "wallet_analytics: collecting HyperSync data for {} (from_block={} to_block_excl={:?})…",
        cli.address, cli.from_block, cli.to_block_excl
    );
    // Stream instead of collecting: avoids timeouts and avoids holding the entire QueryResponse
    // (blocks/txs/logs/traces) in memory for long wallet histories.
    let stream_cfg = StreamConfig {
        concurrency: cli.hs_concurrency as usize,
        batch_size: 500,
        max_batch_size: 20_000,
        min_batch_size: 200,
        response_bytes_ceiling: 200_000,
        response_bytes_floor: 100_000,
        ..StreamConfig::default()
    };

    let t_all = Instant::now();
    let t_class = Instant::now();
    let mut aggregates = WalletAggregates {
        transaction_count: 0,
        ..Default::default()
    };
    let mut archive_height: Option<u64> = None;
    let mut hypersync_server_ms: u64 = 0;
    let mut processed_hashes: HashSet<String> = HashSet::new();
    let mut processed_count: usize = 0;

    // Do not keep all per-tx records in memory. For active wallets, `ProductTxResponse` is large
    // and storing everything in a Vec can OOM the process and get it killed.
    let tx_ndjson_path = format!("{}.tx.ndjson", cli.output.display());
    let tx_file = File::create(&tx_ndjson_path)
        .with_context(|| format!("create tx ndjson output {:?}", tx_ndjson_path))?;
    let mut tx_writer = BufWriter::new(tx_file);

    eprintln!(
        "wallet_analytics: writing per-tx NDJSON to {} (product={})",
        tx_ndjson_path, cli.include_product
    );

    eprintln!(
        "wallet_analytics: streaming HyperSync data (hs_concurrency={}, batch_size={}, response_bytes_ceiling={}); per-chunk jobs={}",
        stream_cfg.concurrency,
        stream_cfg.batch_size,
        stream_cfg.response_bytes_ceiling,
        cli.jobs
    );

    let mut receiver = client
        .stream(query, stream_cfg)
        .await
        .context("hypersync stream")?;

    let mut chunk_idx: u64 = 0;
    let sem = Arc::new(tokio::sync::Semaphore::new(cli.jobs));
    'outer: while let Some(resp) = receiver.recv().await {
        let hs_response = resp.context("hypersync stream response")?;
        chunk_idx += 1;
        hypersync_server_ms += hs_response.total_execution_time;
        if archive_height.is_none() {
            archive_height = hs_response.archive_height;
        }

        eprintln!(
            "wallet_analytics: chunk {} received (next_block={}, server_time_ms_cum={})",
            chunk_idx,
            hs_response.next_block,
            hypersync_server_ms
        );

        let mut chunk_hashes = transaction_hashes_from_response(&hs_response);
        chunk_hashes.sort();

        let room = match cli.max_txs {
            Some(lim) => lim.saturating_sub(processed_count),
            None => usize::MAX,
        };
        if room == 0 {
            eprintln!(
                "wallet_analytics: reached --max-txs={} (stopping before chunk processing).",
                cli.max_txs.unwrap_or(0)
            );
            break 'outer;
        }

        let new_hashes: Vec<String> = chunk_hashes
            .into_iter()
            .filter(|h| processed_hashes.insert(h.clone()))
            .take(room)
            .collect();

        if new_hashes.is_empty() {
            continue;
        }

        let hs_arc = Arc::new(hs_response);
        let mut handles = Vec::with_capacity(new_hashes.len());
        for (ord, tx_hash) in new_hashes.into_iter().enumerate() {
            let permit = sem
                .clone()
                .acquire_owned()
                .await
                .expect("classification semaphore");
            let hs = Arc::clone(&hs_arc);
            let resolver = price_resolver.clone();
            let registry = Arc::clone(&registry);
            let include_product = cli.include_product;
            let debug_hash = cli.debug_hash.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                let rec = process_one_tx(
                    tx_hash,
                    hs,
                    wallet_addr,
                    resolver,
                    include_product,
                    registry,
                    debug_hash,
                )
                .await;
                (ord, rec)
            }));
        }

        let mut batch: Vec<(usize, WalletTxRecord)> = Vec::with_capacity(handles.len());
        for h in handles {
            let pair = h
                .await
                .map_err(|e| anyhow::anyhow!("classification task join: {e}"))?;
            batch.push(pair);
        }
        batch.sort_by_key(|(ord, _)| *ord);

        for (_, rec) in batch {
            merge_tx_into_aggregates(&cli, &mut aggregates, &rec);

            serde_json::to_writer(&mut tx_writer, &rec).context("serialize tx record")?;
            tx_writer.write_all(b"\n").context("write newline")?;

            processed_count += 1;
            aggregates.transaction_count = processed_count;

            if processed_count % cli.log_every == 0 {
                eprintln!(
                    "wallet_analytics: classified {} txs so far (elapsed_class_ms={})",
                    processed_count,
                    t_class.elapsed().as_millis() as u64
                );
            }

            if let Some(limit) = cli.max_txs {
                if processed_count >= limit {
                    eprintln!(
                        "wallet_analytics: reached --max-txs={} (stopping early).",
                        limit
                    );
                    break 'outer;
                }
            }
        }
    }

    let class_wall_ms = t_class.elapsed().as_millis() as u64;
    let total_wall_ms = t_all.elapsed().as_millis() as u64;

    let summary = WalletAnalyticsSummary {
        meta: ReportMeta {
            schema_version: SCHEMA_VERSION,
            generated_at_iso: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            wallet_address: cli.address.clone(),
            chain: "ethereum".to_string(),
            hypersync_url: url.clone(),
            from_block: cli.from_block,
            to_block_excl: cli.to_block_excl,
            archive_height,
            registry_path: cli.registry_path.display().to_string(),
            pnl_enabled: eth_rpc_url.is_some(),
            include_product: cli.include_product,
            timings_ms: TimingsMs {
                hypersync_collect_wall: total_wall_ms, // streaming+classification share the same wall clock
                hypersync_server: hypersync_server_ms,
                classification_wall: class_wall_ms,
                total_wall: total_wall_ms,
            },
        },
        aggregates,
        transactions_count: processed_count,
        transactions_ndjson_path: tx_ndjson_path,
    };

    let f = File::create(&cli.output)
        .with_context(|| format!("create output {:?}", cli.output))?;
    let w = BufWriter::new(f);
    serde_json::to_writer_pretty(w, &summary).context("serialize summary JSON")?;

    eprintln!(
        "wallet_analytics: wrote {} txs. summary={:?}, tx_ndjson={} (total wall {} ms)",
        summary.transactions_count,
        cli.output,
        summary.transactions_ndjson_path,
        total_wall_ms
    );

    Ok(())
}

async fn process_one_tx(
    tx_hash: String,
    hs_response: Arc<QueryResponse>,
    wallet_addr: Address,
    price_resolver: Option<Arc<LayeredPriceResolver>>,
    include_product: bool,
    registry: Arc<JsonProtocolRegistry>,
    debug_hash: Option<String>,
) -> WalletTxRecord {
    let debug_this =
        debug_hash
            .as_ref()
            .is_some_and(|h| h.eq_ignore_ascii_case(tx_hash.as_str()));
    if debug_this {
        eprintln!("wallet_analytics DEBUG: tx_hash={}", tx_hash);
    }

    let t_bundle = Instant::now();
    let bundle = match bundle_from_response(hs_response.as_ref(), tx_hash.as_str()) {
        Some(b) => b,
        None => {
            return WalletTxRecord {
                tx_hash,
                block_number: None,
                block_timestamp: None,
                transaction_index: None,
                ingest_error: Some("bundle_from_response: not found".to_string()),
                pipeline_error: None,
                product_error: None,
                execution_success: false,
                gas_used: 0,
                wallet_is_initiator: false,
                l5_root_class: String::new(),
                l5_topology: None,
                l5_outcome: None,
                l5_supply_effect: None,
                l5_system_kind: None,
                l6_primitive: String::new(),
                l6_initiator: String::new(),
                l6_semantic_strategy_label: None,
                l6_primary_scorer_strategy: None,
                l6_primary_scorer_score: None,
                l6_composite: false,
                l6_composite_complexity: String::new(),
                l6_core_strategy: String::new(),
                l6_funding_strategy: String::new(),
                l6_capital_source: String::new(),
                l6_debt_lifecycle: String::new(),
                l6_route_len: 0,
                l6_activated_strategy_count: 0,
                l6_counterparty_count: 0,
                l6_value_conserved: false,
                l6_capital_cycle: false,
                transfer_count: 0,
                primitive_count: 0,
                execution_graph_largest_component: 0,
                pnl_net_balance_change_usd: None,
                pnl_realized_usd: None,
                pnl_gas_cost_usd: None,
                pnl_execution_pnl_usd: None,
                pnl_flash_loan_fees_usd: None,
                pnl_is_closed_cycle: None,
                pnl_valuation_confidence_tier: None,
                pnl_valuation_warnings: None,
                pnl_proposer_payment_usd: None,
                product: None,
            };
        }
    };
    if debug_this {
        eprintln!(
            "wallet_analytics DEBUG: bundle_from_response {} ms",
            t_bundle.elapsed().as_millis() as u64
        );
    }

    let block_number = bundle.block.number;
    let block_timestamp = bundle
        .block
        .timestamp
        .as_ref()
        .map(|q| quantity_to_u64(q));
    let transaction_index = bundle
        .transaction
        .transaction_index
        .map(|idx| u32::try_from(u64::from(idx)).unwrap_or(u32::MAX));

    let raw = match raw_transaction_from_bundle(&bundle) {
        Ok(r) => r,
        Err(e) => {
            return WalletTxRecord {
                tx_hash,
                block_number,
                block_timestamp,
                transaction_index,
                ingest_error: Some(format!("raw_transaction_from_bundle: {e}")),
                pipeline_error: None,
                product_error: None,
                execution_success: false,
                gas_used: 0,
                wallet_is_initiator: false,
                l5_root_class: String::new(),
                l5_topology: None,
                l5_outcome: None,
                l5_supply_effect: None,
                l5_system_kind: None,
                l6_primitive: String::new(),
                l6_initiator: String::new(),
                l6_semantic_strategy_label: None,
                l6_primary_scorer_strategy: None,
                l6_primary_scorer_score: None,
                l6_composite: false,
                l6_composite_complexity: String::new(),
                l6_core_strategy: String::new(),
                l6_funding_strategy: String::new(),
                l6_capital_source: String::new(),
                l6_debt_lifecycle: String::new(),
                l6_route_len: 0,
                l6_activated_strategy_count: 0,
                l6_counterparty_count: 0,
                l6_value_conserved: false,
                l6_capital_cycle: false,
                transfer_count: 0,
                primitive_count: 0,
                execution_graph_largest_component: 0,
                pnl_net_balance_change_usd: None,
                pnl_realized_usd: None,
                pnl_gas_cost_usd: None,
                pnl_execution_pnl_usd: None,
                pnl_flash_loan_fees_usd: None,
                pnl_is_closed_cycle: None,
                pnl_valuation_confidence_tier: None,
                pnl_valuation_warnings: None,
                pnl_proposer_payment_usd: None,
                product: None,
            };
        }
    };

    let is_contract_creation = raw.to.is_none();
    let block_number_u64 = raw.block_number;

    let t_sem = Instant::now();
    let pipeline_join = tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (outcome, gas, _mov, transfers, flow, primitives, semantic) =
                run_with_semantic(raw, None);
            let class = classify_transaction(TxContext {
                transfers: &transfers,
                primitives: &primitives,
                deltas: &flow,
                is_contract_creation,
            });
            (outcome, gas, transfers, flow, primitives, semantic, class)
        }))
    })
    .await;

    let (
        outcome,
        gas,
        transfers,
        flow,
        primitives,
        semantic,
        class,
        pipeline_error,
    ) = match pipeline_join {
        Err(e) => {
            return WalletTxRecord {
                tx_hash,
                block_number,
                block_timestamp,
                transaction_index,
                ingest_error: None,
                pipeline_error: Some(format!("engine spawn_blocking join: {e}")),
                product_error: None,
                execution_success: false,
                gas_used: 0,
                wallet_is_initiator: false,
                l5_root_class: String::new(),
                l5_topology: None,
                l5_outcome: None,
                l5_supply_effect: None,
                l5_system_kind: None,
                l6_primitive: String::new(),
                l6_initiator: String::new(),
                l6_semantic_strategy_label: None,
                l6_primary_scorer_strategy: None,
                l6_primary_scorer_score: None,
                l6_composite: false,
                l6_composite_complexity: String::new(),
                l6_core_strategy: String::new(),
                l6_funding_strategy: String::new(),
                l6_capital_source: String::new(),
                l6_debt_lifecycle: String::new(),
                l6_route_len: 0,
                l6_activated_strategy_count: 0,
                l6_counterparty_count: 0,
                l6_value_conserved: false,
                l6_capital_cycle: false,
                transfer_count: 0,
                primitive_count: 0,
                execution_graph_largest_component: 0,
                pnl_net_balance_change_usd: None,
                pnl_realized_usd: None,
                pnl_gas_cost_usd: None,
                pnl_execution_pnl_usd: None,
                pnl_flash_loan_fees_usd: None,
                pnl_is_closed_cycle: None,
                pnl_valuation_confidence_tier: None,
                pnl_valuation_warnings: None,
                pnl_proposer_payment_usd: None,
                product: None,
            };
        }
        Ok(Err(_panic)) => {
            if debug_this {
                eprintln!(
                    "wallet_analytics DEBUG: run_with_semantic+classify panicked after {} ms",
                    t_sem.elapsed().as_millis() as u64
                );
            }
            return WalletTxRecord {
                tx_hash,
                block_number,
                block_timestamp,
                transaction_index,
                ingest_error: None,
                pipeline_error: Some("pipeline panic (engine / semantic)".to_string()),
                product_error: None,
                execution_success: false,
                gas_used: 0,
                wallet_is_initiator: false,
                l5_root_class: String::new(),
                l5_topology: None,
                l5_outcome: None,
                l5_supply_effect: None,
                l5_system_kind: None,
                l6_primitive: String::new(),
                l6_initiator: String::new(),
                l6_semantic_strategy_label: None,
                l6_primary_scorer_strategy: None,
                l6_primary_scorer_score: None,
                l6_composite: false,
                l6_composite_complexity: String::new(),
                l6_core_strategy: String::new(),
                l6_funding_strategy: String::new(),
                l6_capital_source: String::new(),
                l6_debt_lifecycle: String::new(),
                l6_route_len: 0,
                l6_activated_strategy_count: 0,
                l6_counterparty_count: 0,
                l6_value_conserved: false,
                l6_capital_cycle: false,
                transfer_count: 0,
                primitive_count: 0,
                execution_graph_largest_component: 0,
                pnl_net_balance_change_usd: None,
                pnl_realized_usd: None,
                pnl_gas_cost_usd: None,
                pnl_execution_pnl_usd: None,
                pnl_flash_loan_fees_usd: None,
                pnl_is_closed_cycle: None,
                pnl_valuation_confidence_tier: None,
                pnl_valuation_warnings: None,
                pnl_proposer_payment_usd: None,
                product: None,
            };
        }
        Ok(Ok(tup)) => {
            let (o, g, t, f, p, s, c) = tup;
            (o, g, t, f, p, s, c, None)
        }
    };

    let execution_success = outcome.is_success();
    let gas_used: u64 = gas.gas_used.try_into().unwrap_or(u64::MAX);

    let (l5_root, l5_topology, l5_outcome, l5_supply, l5_system) = match &class {
        TransactionClass::EconomicStrategy(s) => (
            "EconomicStrategy".to_string(),
            Some(format!("{:?}", s.topology)),
            Some(format!("{:?}", s.outcome)),
            Some(format!("{:?}", s.supply)),
            None,
        ),
        TransactionClass::SystemOperation(k) => (
            "SystemOperation".to_string(),
            None,
            None,
            None,
            Some(format!("{:?}", k)),
        ),
    };

    let l6_label = semantic.semantic_strategy.map(semantic_strategy_str);
    let (l6_primary_name, l6_primary_score) = semantic
        .strategy_result
        .primary
        .as_ref()
        .map(|p| (Some(format!("{:?}", p.strategy)), Some(p.score)))
        .unwrap_or((None, None));

    let pnl = if let Some(ref resolver) = price_resolver {
        let t_pnl = Instant::now();
        let out = compute_pnl(
            block_number_u64,
            &flow,
            &transfers,
            &primitives,
            &semantic,
            &gas,
            resolver.as_ref(),
        )
        .await;
        if debug_this {
            eprintln!(
                "wallet_analytics DEBUG: compute_pnl {} ms",
                t_pnl.elapsed().as_millis() as u64
            );
        }
        Some(out)
    } else {
        None
    };

    let pnl_net = pnl.as_ref().map(|p| p.net_balance_change_usd);
    let pnl_realized = pnl.as_ref().map(|p| p.realized_pnl_usd);
    let pnl_gas_cost = pnl.as_ref().map(|p| p.gas_cost_usd);
    let pnl_execution = pnl.as_ref().map(|p| p.execution_pnl_usd);
    let pnl_flash = pnl.as_ref().map(|p| p.flash_loan_fees_usd);
    let pnl_closed_cycle = pnl.as_ref().map(|p| p.is_closed_cycle);
    let pnl_conf_tier = pnl
        .as_ref()
        .map(|p| format!("{:?}", p.valuation_confidence.tier));
    let pnl_warns = pnl.as_ref().map(|p| p.valuation_warnings.clone());
    let pnl_proposer = pnl.as_ref().map(|p| p.proposer_payment_usd);

    let (product, product_error) = if include_product {
        let t_product = Instant::now();
        match build_product_response(
            tx_hash.as_str(),
            &outcome,
            &gas,
            &transfers,
            &flow,
            &primitives,
            &semantic,
            pnl.as_ref(),
            &class,
            block_number_u64,
            block_timestamp,
            "ethereum",
            Some(registry.as_ref()),
        ) {
            Ok(p) => {
                if debug_this {
                    eprintln!(
                        "wallet_analytics DEBUG: build_product_response {} ms (ok)",
                        t_product.elapsed().as_millis() as u64
                    );
                }
                (Some(p), None)
            }
            Err(e) => {
                if debug_this {
                    eprintln!(
                        "wallet_analytics DEBUG: build_product_response {} ms (err={})",
                        t_product.elapsed().as_millis() as u64,
                        e
                    );
                }
                (None, Some(e.to_string()))
            }
        }
    } else {
        (None, None)
    };

    if debug_this {
        eprintln!(
            "wallet_analytics DEBUG: total pipeline wall {} ms",
            t_sem.elapsed().as_millis() as u64
        );
    }

    WalletTxRecord {
        tx_hash,
        block_number,
        block_timestamp,
        transaction_index,
        ingest_error: None,
        pipeline_error,
        product_error,
        execution_success,
        gas_used,
        wallet_is_initiator: semantic.initiator == wallet_addr,
        l5_root_class: l5_root,
        l5_topology,
        l5_outcome,
        l5_supply_effect: l5_supply,
        l5_system_kind: l5_system,
        l6_primitive: format!("{:?}", semantic.primitive),
        l6_initiator: addr_hex(&semantic.initiator),
        l6_semantic_strategy_label: l6_label,
        l6_primary_scorer_strategy: l6_primary_name,
        l6_primary_scorer_score: l6_primary_score,
        l6_composite: semantic.strategy_result.composite,
        l6_composite_complexity: format!("{:?}", semantic.strategy_result.composite_complexity),
        l6_core_strategy: format!("{:?}", semantic.economic_narrative.strategy.core_strategy),
        l6_funding_strategy: funding_label(&semantic.economic_narrative.strategy.funding_strategy)
            .to_string(),
        l6_capital_source: format!("{:?}", semantic.economic_meta.capital_source),
        l6_debt_lifecycle: format!("{:?}", semantic.economic_meta.debt_lifecycle),
        l6_route_len: semantic.economic_narrative.route.len(),
        l6_activated_strategy_count: semantic.strategy_result.activated.len(),
        l6_counterparty_count: semantic.counterparty_addresses.len(),
        l6_value_conserved: semantic.economic_summary.value_conserved,
        l6_capital_cycle: semantic.economic_summary.capital_cycle,
        transfer_count: transfers.len(),
        primitive_count: primitives.len(),
        execution_graph_largest_component: semantic
            .execution_graph
            .largest_component_size
            .try_into()
            .unwrap_or(u32::MAX),
        pnl_net_balance_change_usd: pnl_net,
        pnl_realized_usd: pnl_realized,
        pnl_gas_cost_usd: pnl_gas_cost,
        pnl_execution_pnl_usd: pnl_execution,
        pnl_flash_loan_fees_usd: pnl_flash,
        pnl_is_closed_cycle: pnl_closed_cycle,
        pnl_valuation_confidence_tier: pnl_conf_tier,
        pnl_valuation_warnings: pnl_warns,
        pnl_proposer_payment_usd: pnl_proposer,
        product,
    }
}
