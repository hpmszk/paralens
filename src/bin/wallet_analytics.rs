//! Wallet-wide decision exporter.
//!
//! Streams all transactions for a wallet from HyperSync, runs the engine pipeline per transaction,
//! builds [`paralens::DecisionResponse`] per tx (same as `wallet_query` default / `--view decision`),
//! and stores all results in one JSON file (`schema_version` 2).
//!
//! Usage:
//!   cargo run --bin wallet_analytics -- <address> -o decision_wallet.json [--view decision]
//!
//! Environment: `ENVIO_API_TOKEN`, optional `HYPERSYNC_URL`, optional `ETH_RPC_URL` (enables L7).

use alloy_primitives::Address;
use anyhow::Context;
use chrono::{SecondsFormat, Utc};
use hypersync_client::{Client, QueryResponse, StreamConfig};
use hypersync_format::Quantity;
use paralens::{
    build_decision_view_from_analysis, serialize_decision, Action, DecisionCategory, DecisionResponse,
    ingest::{bundle_from_response, raw_transaction_from_bundle, transaction_hashes_from_response},
    pnl::compute_pnl,
    protocol_intelligence::ProtocolIntelligence,
    query::wallet_enrichment_query,
    recompute_intent_with_context,
    run_with_semantic,
    DecisionCalibrationConfig, JsonProtocolRegistry, LayeredPriceResolver,
    PriceProvider, ProtocolRegistry, TxAnalysis, TxStatus,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

const SCHEMA_VERSION: u32 = 2;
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
    pipeline_ok: usize,
    pipeline_error: usize,
    pipeline_ingest_error: u64,
    execution_success: u64,
    execution_failed: u64,
    decision_build_ok: usize,
    decision_build_error: usize,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_action: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_verdict: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_intent: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_strategy: BTreeMap<String, u64>,
    #[serde(serialize_with = "serialize_btree_map_u64")]
    by_topology: BTreeMap<String, u64>,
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

#[derive(Debug, Serialize)]
struct WalletDecisionError {
    tx_hash: String,
    stage: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_number: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_timestamp: Option<u64>,
}

#[derive(Serialize)]
struct WalletAnalyticsSummary {
    meta: ReportMeta,
    aggregates: WalletAggregates,
    decisions_count: usize,
    decisions: Vec<DecisionResponse>,
    errors: Vec<WalletDecisionError>,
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

fn as_price_provider(resolver: &LayeredPriceResolver) -> &dyn PriceProvider {
    resolver
}

fn merge_decision_into_aggregates(
    aggregates: &mut WalletAggregates,
    decision: Option<&DecisionResponse>,
    error: Option<&WalletDecisionError>,
) {
    if let Some(d) = decision {
        aggregates.pipeline_ok += 1;
        aggregates.decision_build_ok += 1;
        if matches!(d.status, TxStatus::Success) {
            aggregates.execution_success += 1;
        } else {
            aggregates.execution_failed += 1;
        }
        let action = match d.action {
            Action::Ignore => "ignore",
            Action::Monitor => "monitor",
            Action::Alert => "alert",
        }
        .to_string();
        let category = match d.category {
            DecisionCategory::Risk => "risk",
            DecisionCategory::Opportunity => "opportunity",
            DecisionCategory::Neutral => "neutral",
        }
        .to_string();
        bump(&mut aggregates.by_action, action);
        bump(&mut aggregates.by_verdict, category);
        bump(&mut aggregates.by_intent, d.intent.clone());
        let strat = d.strategy.clone().unwrap_or_else(|| "none".to_string());
        bump(&mut aggregates.by_strategy, strat);
        bump(&mut aggregates.by_topology, d.topology.clone());
        update_range(aggregates, Some(d.block_number));
        return;
    }

    if let Some(err) = error {
        if err.stage.contains("ingest") {
            aggregates.pipeline_ingest_error += 1;
        } else {
            aggregates.pipeline_error += 1;
        }
        aggregates.decision_build_error += 1;
        update_range(aggregates, err.block_number);
    }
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
    view: String,
    from_block: u64,
    to_block_excl: Option<u64>,
    registry_path: PathBuf,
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
wallet_analytics — wallet-wide decision JSON export.

Usage:
  wallet_analytics <address> -o <file.json> [--view decision] [options]

Options:
  -o, --output <path>     Output JSON path (required)
  --view <name>           Must be `decision` (default: decision)
  --from-block <n>        Inclusive start block (default: 0)
  --to-block-excl <n>     Exclusive end block (default: chain tip)
  --registry <path>       Protocol registry JSON (default: {DEFAULT_REGISTRY})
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
    let mut view = "decision".to_string();
    let mut from_block: u64 = 0;
    let mut to_block_excl: Option<u64> = None;
    let mut registry_path = PathBuf::from(DEFAULT_REGISTRY);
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
            "--view" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--view requires a value"))?
                    .to_lowercase();
                view = v;
                i += 2;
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
        view,
        from_block,
        to_block_excl,
        registry_path,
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

    let _wallet_addr: Address = cli
        .address
        .parse()
        .map_err(|e| anyhow::anyhow!("invalid wallet address: {e}"))?;
    if cli.view != "decision" {
        anyhow::bail!("wallet_analytics only supports --view decision");
    }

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

    let mut decisions: Vec<DecisionResponse> = Vec::new();
    let mut errors: Vec<WalletDecisionError> = Vec::new();

    eprintln!(
        "wallet_analytics: mode=decision output={:?}",
        cli.output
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
            let debug_hash = cli.debug_hash.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                let rec = process_one_tx(
                    tx_hash,
                    hs,
                    resolver,
                    registry,
                    debug_hash,
                )
                .await;
                (ord, rec)
            }));
        }

        let mut batch: Vec<(usize, TxDecisionResult)> = Vec::with_capacity(handles.len());
        for h in handles {
            let pair = h
                .await
                .map_err(|e| anyhow::anyhow!("classification task join: {e}"))?;
            batch.push(pair);
        }
        batch.sort_by_key(|(ord, _)| *ord);

        for (_, rec) in batch {
            match rec {
                TxDecisionResult::Success(decision) => {
                    merge_decision_into_aggregates(&mut aggregates, Some(&decision), None);
                    decisions.push(decision);
                }
                TxDecisionResult::Error(err) => {
                    merge_decision_into_aggregates(&mut aggregates, None, Some(&err));
                    errors.push(err);
                }
            }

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
            include_product: false,
            timings_ms: TimingsMs {
                hypersync_collect_wall: total_wall_ms, // streaming+classification share the same wall clock
                hypersync_server: hypersync_server_ms,
                classification_wall: class_wall_ms,
                total_wall: total_wall_ms,
            },
        },
        aggregates,
        decisions_count: decisions.len(),
        decisions,
        errors,
    };

    let f = File::create(&cli.output)
        .with_context(|| format!("create output {:?}", cli.output))?;
    let w = BufWriter::new(f);
    serde_json::to_writer_pretty(w, &summary).context("serialize summary JSON")?;

    eprintln!(
        "wallet_analytics: wrote {} decisions ({} errors). file={:?} (total wall {} ms)",
        summary.decisions_count,
        summary.errors.len(),
        cli.output,
        total_wall_ms
    );

    Ok(())
}

enum TxDecisionResult {
    Success(DecisionResponse),
    Error(WalletDecisionError),
}

fn tx_error(
    tx_hash: String,
    stage: &str,
    message: String,
    block_number: Option<u64>,
    block_timestamp: Option<u64>,
) -> TxDecisionResult {
    TxDecisionResult::Error(WalletDecisionError {
        tx_hash,
        stage: stage.to_string(),
        message,
        block_number,
        block_timestamp,
    })
}

async fn process_one_tx(
    tx_hash: String,
    hs_response: Arc<QueryResponse>,
    price_resolver: Option<Arc<LayeredPriceResolver>>,
    registry: Arc<JsonProtocolRegistry>,
    debug_hash: Option<String>,
) -> TxDecisionResult {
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
            return tx_error(
                tx_hash,
                "ingest.bundle_from_response",
                "bundle_from_response: not found".to_string(),
                None,
                None,
            );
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
    let raw = match raw_transaction_from_bundle(&bundle) {
        Ok(r) => r,
        Err(e) => {
            return tx_error(
                tx_hash,
                "ingest.raw_transaction_from_bundle",
                format!("raw_transaction_from_bundle: {e}"),
                block_number,
                block_timestamp,
            );
        }
    };
    let raw_for_analysis = raw.clone();

    let block_number_u64 = raw.block_number;
    let tx_action = paralens::detect_protocol_action(&raw);

    let t_sem = Instant::now();
    let pipeline_join = tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (outcome, gas, _mov, transfers, flow, primitives, semantic, class) =
                run_with_semantic(raw, None);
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
            return tx_error(
                tx_hash,
                "pipeline.spawn_blocking_join",
                format!("engine spawn_blocking join: {e}"),
                block_number,
                block_timestamp,
            );
        }
        Ok(Err(_panic)) => {
            if debug_this {
                eprintln!(
                    "wallet_analytics DEBUG: run_with_semantic+classify panicked after {} ms",
                    t_sem.elapsed().as_millis() as u64
                );
            }
            return tx_error(
                tx_hash,
                "pipeline.panic",
                "pipeline panic (engine / semantic)".to_string(),
                block_number,
                block_timestamp,
            );
        }
        Ok(Ok(tup)) => {
            let (o, g, t, f, p, s, c) = tup;
            (o, g, t, f, p, s, c, None)
        }
    };

    let protocol_intel = ProtocolIntelligence::build(&flow, tx_action);
    let pnl = if let Some(ref resolver) = price_resolver {
        let t_pnl = Instant::now();
        let out = compute_pnl(
            block_number_u64,
            &flow,
            &transfers,
            &primitives,
            &semantic,
            &gas,
            as_price_provider(resolver.as_ref()),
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

    let l7 = pnl.as_ref().map(paralens::L7Hints::from);
    let semantic = recompute_intent_with_context(
        semantic,
        Some(registry.as_ref() as &dyn ProtocolRegistry),
        &transfers,
        &flow,
        &primitives,
        l7.as_ref(),
    );

    let analysis = TxAnalysis::assemble(
        &raw_for_analysis,
        &outcome,
        &gas,
        &class,
        &semantic,
        pnl.as_ref(),
        &flow,
        &transfers,
        &primitives,
    );
    let derived = analysis.derived_metrics();
    let calibration = DecisionCalibrationConfig::from_env();
    let reg_ref: &dyn ProtocolRegistry = registry.as_ref();
    let decision_view = build_decision_view_from_analysis(
        &analysis,
        derived.as_ref(),
        &protocol_intel,
        reg_ref,
        &calibration,
    );
    let decision = serialize_decision(&analysis, &decision_view);

    if debug_this {
        eprintln!(
            "wallet_analytics DEBUG: total pipeline wall {} ms",
            t_sem.elapsed().as_millis() as u64
        );
    }

    if let Some(err) = pipeline_error {
        return tx_error(tx_hash, "pipeline.error", err, block_number, block_timestamp);
    }
    TxDecisionResult::Success(decision)
}
