//! Wallet-level analysis: fetch txs from Envio, classify each via the paralens pipeline.
//!
//! Usage:
//!   cargo run --bin fetch_wallet -- <address>
//!   cargo run --bin fetch_wallet -- --refresh <address>
//!
//! Persistent datastore (see `paralens::datastore`):
//!   `.paralens_data/` by default (`PARALENS_DATA_DIR` to override) stores every HyperSync
//!   stream chunk and Chainnodes JSON-RPC / trace response. Re-runs skip network when data
//!   is already on disk (`--refresh` / `--refresh-txns` bypass HyperSync / Chainnodes reads).
//!
//! Environment:
//!   ENVIO_API_TOKEN (required)
//!   TRACE_RPC_URL, QUICKNODE_RPC_URL, or CHAINNODES_API_KEY (debug_traceTransaction host)
//!   HYPERSYNC_URL (optional)
//!   PARALENS_DATA_DIR (optional)

#[path = "fetch_wallet/classify_tui.rs"]
mod classify_tui;

use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use alloy_primitives::{Address, B256};
use anyhow::Context;
use futures::StreamExt;
use classify_tui::run_classification;
use comfy_table::modifiers::UTF8_ROUND_CORNERS;
use comfy_table::presets::UTF8_FULL;
use comfy_table::{Cell, CellAlignment, ContentArrangement, Table};
use hypersync_client::{Client, StreamConfig};
use paralens::datastore::{
    dedupe_wallet_transactions, wallet_txs_from_stored_chunk, DataStore, HyperSyncWalletManifest,
    StoredHyperSyncChunk, DEFAULT_DATA_DIR, SCHEMA_VERSION,
};
use paralens::economic_valuation::fetch_block_timestamps;
use paralens::l2_ledger::tvfg::LaneId;
use paralens::l6_economic::policy::PinnedPrice;
use paralens_wallet::persistence::Persistence;
use paralens_wallet::position_accounting::ReplayRecord;
use paralens_wallet::presentation::intel_row::{WalletClassifyRowV4, WalletRowContext};
use paralens_wallet::presentation::registry_candidates::{
    write_registry_candidates, RegistryCandidateAccumulator,
};
use paralens_wallet::presentation::report::{
    compute_portfolio_pnl, merge_latest_prices, unix_to_ymd, write_report, ReportMeta,
};
use paralens::reconstruction::ingestion::{ChainId, ChainProvider, HyperSyncProvider};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::registry::RegistryResolverImpl;
use paralens::wallet_query::{
    hypersync_chunk_stats, take_recent, unique_wallet_transaction_count, wallet_index_query,
    wallet_transactions_from_response, WalletTxRef,
};

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const DEFAULT_LIMIT: usize = 74225;

/// QuickNode free-tier allows 15 req/s. We keep it only for `prestateTracer`
/// balance diffs (HyperSync serves everything else), so cap prestate calls to
/// stay under that ceiling on cold caches.
const PRESTATE_RPS: u32 = 15;

/// Minimum-interval limiter: enforces `<= n` acquisitions per second across the
/// (sequential) classification loop. Cheap; only sleeps when ahead of schedule.
struct RateLimiter {
    interval: std::time::Duration,
    next: tokio::sync::Mutex<Instant>,
}

impl RateLimiter {
    fn per_second(n: u32) -> Self {
        Self {
            interval: std::time::Duration::from_secs_f64(1.0 / n.max(1) as f64),
            next: tokio::sync::Mutex::new(Instant::now()),
        }
    }

    async fn acquire(&self) {
        let mut next = self.next.lock().await;
        let now = Instant::now();
        if now < *next {
            tokio::time::sleep(*next - now).await;
        }
        *next = Instant::now() + self.interval;
    }
}

fn prestate_limiter() -> &'static RateLimiter {
    static LIMITER: std::sync::OnceLock<RateLimiter> = std::sync::OnceLock::new();
    LIMITER.get_or_init(|| RateLimiter::per_second(PRESTATE_RPS))
}

/// Fetch ground-truth balance diffs for L6 (fee-on-transfer / rebasing guard),
/// rate-limited to the QuickNode free-tier ceiling. Failures degrade to `None`
/// (the diff is a valuation guardrail, never a classification input).
async fn fetch_balance_diff<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
) -> Option<paralens::l1_evidence::BalanceDiff> {
    prestate_limiter().acquire().await;
    match provider.fetch_prestate_diff(tx_hash).await {
        Ok(diff) => diff,
        Err(err) => {
            tracing::warn!(tx = %format!("{tx_hash:#x}"), error = %err, "prestate unavailable");
            None
        }
    }
}

pub(crate) fn progress(message: impl AsRef<str>) {
    eprintln!("fetch_wallet: {}", message.as_ref());
    let _ = io::stderr().flush();
}

pub(crate) fn progress_phase(message: impl AsRef<str>) {
    eprintln!();
    eprintln!("fetch_wallet: === {} ===", message.as_ref());
    let _ = io::stderr().flush();
}

pub(crate) fn progress_step(message: impl AsRef<str>) {
    eprintln!("fetch_wallet:   {}", message.as_ref());
    let _ = io::stderr().flush();
}

pub(crate) fn verbose_stage(stage: &'static str) {
    progress_step(stage);
}

struct Cli {
    address: String,
    from_block: u64,
    to_block_excl: Option<u64>,
    limit: usize,
    refresh_wallet: bool,
    refresh_txns: bool,
    resume_classify: bool,
    verbose: bool,
    /// When set, skip the TUI and write the full wallet report bundle into this directory.
    report_dir: Option<PathBuf>,
    /// Reuse classified results from `classified_cache.jsonl` in the report dir
    /// (and rewrite it after the run) so incremental cron runs only pay for new
    /// transactions. Off by default: after an engine fix you want a full re-run.
    classified_cache: bool,
}

fn print_usage() {
    eprintln!(
        "\
fetch_wallet — classify recent wallet transactions

Usage:
  fetch_wallet <address>
  fetch_wallet --address <address>
  fetch_wallet --refresh <address>
  fetch_wallet --limit 500 <address>

Note: pass the address without a leading `--` (not `--0x...`).

Options:
  --address <addr>       Wallet address (alternative to positional)
  --from-block <n>       Inclusive start (default: 0)
  --to-block-excl <n>    Exclusive end (default: chain tip)
  --limit <n>            Max transactions to classify (default: {DEFAULT_LIMIT})
  --refresh              Re-fetch wallet tx list from HyperSync
  --refresh-txns         Re-fetch transaction details from Chainnodes
  --resume-classify      Resume a saved classification checkpoint
  --verbose, -v          Live stderr progress: pipeline phase banners, per-tx lines,
                         and L0–L6 substeps during classification
  --report <dir>         Write wallet report bundle to <dir> (headless; no TUI):
                         wallet_report.csv, wallet_report.html, wallet_intel.json,
                         wallet_intel_brief.md, wallet_analytics.html,
                         wallet_episodes.csv, ai_analyst_prompt.md
  --classified-cache     With --report: reuse results from classified_cache.jsonl
                         in the report dir so only new transactions are classified
                         (cache is versioned; a version bump forces a full re-run).
                         Leave off when validating engine changes.

Wallet list uses a lightweight HyperSync stream (newest-first) with per-chunk progress.
Classification uses a live Ratatui TUI (newest first): a copy all, c copy hash, p pause, s save & stop, q quit.
With --report, classification runs headless and emits the CSV + HTML report instead of the TUI.
Use --verbose with --report to see each transaction and pipeline stage on stderr.

Environment: ENVIO_API_TOKEN, HYPERSYNC_URL, Chainnodes RPC env, PARALENS_DATA_DIR
"
    );
}

fn parse_cli() -> anyhow::Result<Option<Cli>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return Ok(None);
    }

    let mut from_block: u64 = 0;
    let mut to_block_excl: Option<u64> = None;
    let mut limit = DEFAULT_LIMIT;
    let mut refresh_wallet = false;
    let mut refresh_txns = false;
    let mut resume_classify = false;
    let mut verbose = false;
    let mut report_dir: Option<PathBuf> = None;
    let mut classified_cache = false;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--refresh" => {
                refresh_wallet = true;
                i += 1;
            }
            "--refresh-txns" => {
                refresh_txns = true;
                i += 1;
            }
            "--resume-classify" => {
                resume_classify = true;
                i += 1;
            }
            "--classified-cache" => {
                classified_cache = true;
                i += 1;
            }
            "--verbose" | "-v" => {
                verbose = true;
                i += 1;
            }
            "--from-block" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--from-block requires a number"))?;
                from_block = v.parse().context("--from-block")?;
                i += 2;
            }
            "--to-block-excl" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--to-block-excl requires a number"))?;
                to_block_excl = Some(v.parse().context("--to-block-excl")?);
                i += 2;
            }
            "--limit" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--limit requires a number"))?;
                limit = v.parse().context("--limit")?;
                i += 2;
            }
            "--report" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--report requires an output directory"))?;
                report_dir = Some(PathBuf::from(v));
                i += 2;
            }
            "--address" | "--wallet" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--address requires a wallet address"))?;
                positionals.push(normalize_address(v));
                i += 2;
            }
            // Protocol-scoped fetch: resolve the registry protocol id to its
            // contract set and fetch activity on it. v1 supports single-contract
            // protocols (Morpho Blue = one singleton); the log-union capture for
            // bundler-routed traffic (`protocol_activity_query`) is wired next to
            // its live HyperSync verification.
            "--protocol" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--protocol requires a registry id, e.g. morpho_blue"))?;
                let registry = paralens::registry::load_embedded_ethereum_registry()?;
                let contracts = registry.contracts_by_protocol(1, v);
                anyhow::ensure!(
                    !contracts.is_empty(),
                    "protocol {v:?} has no registered contracts"
                );
                anyhow::ensure!(
                    contracts.len() == 1,
                    "protocol {v:?} has {} contracts; multi-contract protocol fetch lands with the vault expansion",
                    contracts.len()
                );
                positionals.push(normalize_address(&format!("{:#x}", contracts[0].address)));
                i += 2;
            }
            a if a.starts_with('-') => {
                if let Some(addr) = parse_address_arg(a) {
                    positionals.push(addr);
                    i += 1;
                } else {
                    anyhow::bail!(
                        "unknown option {a:?} (try --help). Pass the wallet as a positional address, e.g. fetch_wallet 0xabc..."
                    );
                }
            }
            _ => {
                positionals.push(normalize_address(&args[i]));
                i += 1;
            }
        }
    }

    let address = positionals
        .first()
        .ok_or_else(|| anyhow::anyhow!("missing <address> (try --help)"))?;
    if positionals.len() > 1 {
        anyhow::bail!("too many arguments: {:?}", &positionals[1..]);
    }

    Ok(Some(Cli {
        address: normalize_address(address),
        from_block,
        to_block_excl,
        limit,
        refresh_wallet,
        refresh_txns,
        resume_classify,
        verbose,
        report_dir,
        classified_cache,
    }))
}

fn normalize_address(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.starts_with("0x") {
        s
    } else {
        format!("0x{s}")
    }
}

/// Accept `--0xabc...`, `--address=0xabc...`, or a plain positional address.
fn parse_address_arg(arg: &str) -> Option<String> {
    let trimmed = arg.trim();
    if let Some(rest) = trimmed.strip_prefix("--") {
        if let Some((key, value)) = rest.split_once('=') {
            if matches!(key, "address" | "wallet") && !value.is_empty() {
                return Some(normalize_address(value));
            }
        }
        if rest.starts_with("0x") || looks_like_raw_address(rest) {
            return Some(normalize_address(rest));
        }
        return None;
    }
    if trimmed.starts_with("0x") || looks_like_raw_address(trimmed) {
        return Some(normalize_address(trimmed));
    }
    None
}

fn looks_like_raw_address(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

async fn load_wallet_index_from_store(
    store: &DataStore,
    query_id: &str,
    limit: usize,
) -> anyhow::Result<Option<Vec<WalletTxRef>>> {
    if let Some(txs) = store
        .load_hypersync_wallet_result(query_id)
        .await
        .context("load hypersync wallet result")?
    {
        progress(format!(
            "HyperSync datastore hit (result.json) query_id={query_id} txs={}",
            txs.len()
        ));
        return Ok(Some(txs));
    }

    let manifest = store
        .load_hypersync_wallet_manifest(query_id)
        .await
        .context("load hypersync manifest")?;
    let Some(manifest) = manifest else {
        return Ok(None);
    };
    if !manifest.completed {
        return Ok(None);
    }

    let indices = store
        .list_hypersync_chunk_indices(query_id)
        .await
        .context("list hypersync chunks")?;
    if indices.is_empty() {
        return Ok(None);
    }

    progress(format!(
        "HyperSync datastore hit ({} chunks) query_id={query_id}",
        indices.len()
    ));
    let mut accumulated = Vec::new();
    for idx in indices {
        let Some(chunk) = store
            .load_hypersync_chunk(query_id, idx)
            .await
            .context("load hypersync chunk")?
        else {
            continue;
        };
        accumulated.extend(wallet_txs_from_stored_chunk(&chunk));
    }
    let mut transactions = dedupe_wallet_transactions(accumulated);
    if transactions.len() > limit {
        transactions.truncate(limit);
    }
    store
        .store_hypersync_wallet_result(query_id, &transactions)
        .await
        .context("write hypersync wallet result")?;
    Ok(Some(transactions))
}

async fn fetch_wallet_transactions(
    store: Arc<DataStore>,
    address: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
    limit: usize,
) -> anyhow::Result<Vec<WalletTxRef>> {
    let reverse = true;
    let query_id = store.hypersync_wallet_query_id(address, from_block, to_block_excl, reverse);
    if let Some(txs) = load_wallet_index_from_store(store.as_ref(), &query_id, limit).await? {
        return Ok(txs);
    }

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;
    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;
    let query = wallet_index_query(vec![address.to_string()], from_block, to_block_excl)?;
    let stream_config = StreamConfig {
        reverse: true,
        ..StreamConfig::default()
    };
    progress(format!(
        "HyperSync endpoint={url} address={address} from_block={from_block} to_block_excl={} limit={limit} mode=stream-reverse index-only",
        to_block_excl
            .map(|block| block.to_string())
            .unwrap_or_else(|| "tip".to_string())
    ));
    let mut receiver = client
        .stream(query, stream_config)
        .await
        .context("hypersync stream")?;

    let started = Instant::now();
    let mut accumulated: Vec<WalletTxRef> = Vec::new();
    let mut chunk_idx = 0u64;
    let mut total_blocks = 0usize;
    let mut total_tx_rows = 0usize;
    let mut total_logs = 0usize;
    let mut total_traces = 0usize;
    let mut early_stop = false;

    while let Some(chunk) = receiver.recv().await {
        let chunk = chunk.context("hypersync stream chunk")?;
        chunk_idx += 1;
        let stats = hypersync_chunk_stats(&chunk);
        total_blocks += stats.blocks;
        total_tx_rows += stats.txs;
        total_logs += stats.logs;
        total_traces += stats.traces;

        let stored = StoredHyperSyncChunk::from(&chunk);
        store
            .store_hypersync_chunk(&query_id, chunk_idx, &stored)
            .await
            .context("store hypersync chunk")?;

        let chunk_txs = wallet_transactions_from_response(&chunk);
        let chunk_unique = chunk_txs.len();
        accumulated.extend(chunk_txs);
        let unique_total = unique_wallet_transaction_count(&accumulated);

        progress(format!(
            "HyperSync chunk #{chunk_idx} next_block={} +blocks={} +tx_rows={} +tx_unique={} +logs={} +traces={} cumulative_unique_txs={unique_total} elapsed={}ms",
            chunk.next_block,
            stats.blocks,
            stats.txs,
            chunk_unique,
            stats.logs,
            stats.traces,
            started.elapsed().as_millis()
        ));

        if unique_total >= limit {
            progress(format!(
                "HyperSync early stop: reached wallet limit ({limit} unique txs)"
            ));
            early_stop = true;
            break;
        }
    }

    let mut transactions = dedupe_wallet_transactions(accumulated);
    if transactions.len() > limit {
        transactions.truncate(limit);
    }
    progress(format!(
        "HyperSync stream finished chunks={chunk_idx} early_stop={early_stop} rows_tx={total_tx_rows} rows_log={total_logs} rows_trace={total_traces} rows_block={total_blocks} deduped_txs={} elapsed={}ms",
        transactions.len(),
        started.elapsed().as_millis()
    ));

    store
        .store_hypersync_wallet_result(&query_id, &transactions)
        .await
        .context("store hypersync wallet result")?;
    let manifest = HyperSyncWalletManifest {
        schema_version: SCHEMA_VERSION,
        kind: "wallet_index".to_string(),
        address: address.to_string(),
        from_block,
        to_block_excl,
        reverse,
        endpoint_id: store.hypersync_endpoint_id().to_string(),
        chunk_count: chunk_idx,
        completed: true,
        limit,
    };
    store
        .store_hypersync_wallet_manifest(&query_id, &manifest)
        .await
        .context("store hypersync manifest")?;

    Ok(transactions)
}

fn load_default_registry() -> anyhow::Result<RegistryResolverImpl> {
    paralens::registry::load_embedded_ethereum_registry()
}

pub(crate) use paralens_wallet::classify::ClassifyOutcome;

/// Bin-side wrapper: applies the rate-limited prestate balance-diff policy,
/// then delegates to the library classifier
/// ([`paralens_wallet::classify::classify_transaction`]).
pub(crate) async fn classify_transaction<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    tx_hash: B256,
    chain_id: ChainId,
    ctx: WalletRowContext,
    on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)>,
) -> ClassifyOutcome {
    // Prestate is a valuation guardrail, never a classification input, and today
    // `evidence.balance_diff` is stored but never read by any output computation
    // (the FOT/rebasing refusal is decided from the registry). Skipping it is
    // therefore output-identical and removes the 15/s prestate rate-limit — the
    // dominant per-tx cost once L0 is cached. Opt-in via `PARALENS_SKIP_PRESTATE`
    // so the default stays conservative; flip it on in the bulk/cron path.
    let balance_diff = if skip_prestate() {
        None
    } else {
        fetch_balance_diff(provider, tx_hash).await
    };
    paralens_wallet::classify::classify_transaction(
        provider, registry, rpc_url, tx_hash, chain_id, ctx, balance_diff, on_stage,
    )
    .await
}

/// Whether to skip the per-tx prestate fetch (see `classify_transaction`).
fn skip_prestate() -> bool {
    std::env::var("PARALENS_SKIP_PRESTATE")
        .map(|v| matches!(v.trim(), "1" | "true" | "TRUE"))
        .unwrap_or(false)
}

/// Classify every transaction headlessly, returning the raw product rows (no
/// TUI, no `ClassifyRow` display conversion). Used by `--report`.
/// Headless classification output: the product rows plus the inputs needed to
/// replay multi-transaction PnL.
use paralens_wallet::classify::HeadlessClassification;

// --- Classified-result cache (`--classified-cache`) -------------------------
//
// One JSONL file per report dir: a version header line, then one line per
// successfully classified tx holding exactly what the merge loop needs
// (row + replay record + pinned prices). A version mismatch discards the whole
// cache so a changed engine always re-classifies; unclassified (errored) txs
// are never cached so transient RPC failures retry on the next run.

const CLASSIFIED_CACHE_FILE: &str = "classified_cache.jsonl";

fn classified_cache_version() -> String {
    format!(
        "row_v{}+cli_{}",
        WalletClassifyRowV4::SCHEMA_VERSION,
        env!("CARGO_PKG_VERSION")
    )
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ClassifiedCacheHeader {
    classifier_version: String,
}

/// Owned entry read back from the cache.
#[derive(serde::Deserialize)]
struct ClassifiedCacheEntry {
    tx_hash: String,
    row: WalletClassifyRowV4,
    record: Option<ReplayRecord>,
    prices: BTreeMap<LaneId, PinnedPrice>,
}

/// Borrowing twin of [`ClassifiedCacheEntry`] so the merge loop can serialize
/// without cloning the outcome it is about to move.
#[derive(serde::Serialize)]
struct ClassifiedCacheEntryRef<'a> {
    tx_hash: &'a str,
    row: &'a WalletClassifyRowV4,
    record: &'a Option<ReplayRecord>,
    prices: &'a BTreeMap<LaneId, PinnedPrice>,
}

/// Load the cache keyed by lowercase tx hash. Any problem (missing file, stale
/// version, corrupt line) degrades to "classify it fresh" — never an error.
fn load_classified_cache(path: &std::path::Path) -> BTreeMap<String, ClassifiedCacheEntry> {
    let mut entries = BTreeMap::new();
    let Ok(contents) = std::fs::read_to_string(path) else {
        return entries;
    };
    let mut lines = contents.lines();
    let version_ok = lines
        .next()
        .and_then(|line| serde_json::from_str::<ClassifiedCacheHeader>(line).ok())
        .is_some_and(|h| h.classifier_version == classified_cache_version());
    if !version_ok {
        progress(format!(
            "classified cache at {} has a different classifier version — re-classifying everything",
            path.display()
        ));
        return entries;
    }
    for line in lines {
        if let Ok(entry) = serde_json::from_str::<ClassifiedCacheEntry>(line) {
            entries.insert(entry.tx_hash.to_lowercase(), entry);
        }
    }
    entries
}

/// Streaming writer that rewrites the cache atomically: entries land in a tmp
/// file during the run and replace the old cache only on success.
struct ClassifiedCacheWriter {
    tmp_path: PathBuf,
    final_path: PathBuf,
    writer: std::io::BufWriter<std::fs::File>,
}

impl ClassifiedCacheWriter {
    fn create(path: &std::path::Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp_path = path.with_extension(format!("jsonl.tmp{}", std::process::id()));
        let mut writer = std::io::BufWriter::new(std::fs::File::create(&tmp_path)?);
        serde_json::to_writer(
            &mut writer,
            &ClassifiedCacheHeader {
                classifier_version: classified_cache_version(),
            },
        )?;
        writeln!(writer)?;
        Ok(Self {
            tmp_path,
            final_path: path.to_path_buf(),
            writer,
        })
    }

    fn append(&mut self, entry: &ClassifiedCacheEntryRef<'_>) -> anyhow::Result<()> {
        serde_json::to_writer(&mut self.writer, entry)?;
        writeln!(self.writer)?;
        Ok(())
    }

    fn finish(mut self) -> anyhow::Result<()> {
        self.writer.flush()?;
        std::fs::rename(&self.tmp_path, &self.final_path)?;
        Ok(())
    }
}

async fn classify_rows_headless<P: ChainProvider>(
    to_classify: &[WalletTxRef],
    wallet_address: &str,
    provider: &P,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    chain_id: ChainId,
    verbose: bool,
    classified_cache_path: Option<&std::path::Path>,
) -> anyhow::Result<HeadlessClassification> {
    let mut rows = Vec::with_capacity(to_classify.len());
    let mut records: Vec<ReplayRecord> = Vec::with_capacity(to_classify.len());
    let mut latest_prices: std::collections::BTreeMap<LaneId, PinnedPrice> =
        std::collections::BTreeMap::new();
    let total = to_classify.len();

    let cache = classified_cache_path
        .map(load_classified_cache)
        .unwrap_or_default();
    if !cache.is_empty() {
        progress(format!(
            "classified cache: {} reusable results loaded",
            cache.len()
        ));
    }
    let mut cache_writer = match classified_cache_path {
        Some(path) => match ClassifiedCacheWriter::create(path) {
            Ok(writer) => Some(writer),
            Err(e) => {
                eprintln!("warn: classified cache disabled ({}: {e})", path.display());
                None
            }
        },
        None => None,
    };
    // Classification of one tx is independent of every other; only the merge
    // below is order-sensitive. `buffered` (ordered, unlike `buffer_unordered`)
    // yields results in input order, so the merge runs exactly as the old
    // sequential loop did and the output is byte-identical at any concurrency.
    let concurrency: usize = std::env::var("PARALENS_CLASSIFY_CONCURRENCY")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n >= 1)
        .unwrap_or(16);
    progress_phase(format!(
        "classify transactions (0/{total}, concurrency {concurrency})"
    ));

    let cache = &cache;
    let mut outcomes = futures::stream::iter(to_classify.iter().enumerate())
        .map(|(index, tx)| async move {
            // Cache hit: reuse the classified result, re-stamping the two
            // run-positional fields exactly as a fresh classify would set them.
            if let Some(cached) = cache.get(&tx.hash.to_lowercase()) {
                let mut row = cached.row.clone();
                row.wallet_address = wallet_address.to_string();
                row.tx_index = (index as u32).to_string();
                let outcome = ClassifyOutcome {
                    row,
                    unclassified: false,
                    record: cached.record.clone(),
                    prices: cached.prices.clone(),
                };
                return anyhow::Ok((index, tx, outcome, 0u128));
            }

            let tx_hash: B256 = tx
                .hash
                .parse()
                .with_context(|| format!("invalid tx hash {}", tx.hash))?;

            let on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)> =
                if verbose { Some(&verbose_stage) } else { None };

            if verbose {
                progress_step(format!(
                    "[{}/{total}] {} block={}",
                    index + 1,
                    tx.hash,
                    tx.block_number
                ));
            }

            let started = Instant::now();
            let ctx = WalletRowContext {
                wallet_address: wallet_address.to_string(),
                tx_index: index as u32,
            };
            let outcome = classify_transaction(
                provider, registry, rpc_url, tx_hash, chain_id, ctx, on_stage,
            )
            .await;
            anyhow::Ok((index, tx, outcome, started.elapsed().as_millis()))
        })
        .buffered(concurrency);

    while let Some(result) = outcomes.next().await {
        let (index, tx, outcome, elapsed_ms) = result?;
        let n = index + 1;
        let hash_label = &tx.hash;
        let intent_label = outcome.row.intent_label.clone();
        let status = if outcome.unclassified {
            "unclassified"
        } else {
            "ok"
        };
        progress(format!(
            "[{n}/{total}] {hash_label} block={} intent={intent_label} status={status} {elapsed_ms}ms",
            tx.block_number
        ));
        // Persist every successful result (fresh or reused) into the rewritten
        // cache; errored txs are left out so they retry next run.
        if let Some(writer) = cache_writer.as_mut() {
            if !outcome.unclassified {
                let entry = ClassifiedCacheEntryRef {
                    tx_hash: &tx.hash,
                    row: &outcome.row,
                    record: &outcome.record,
                    prices: &outcome.prices,
                };
                if let Err(e) = writer.append(&entry) {
                    eprintln!("warn: classified cache write failed ({e}); disabling cache");
                    cache_writer = None;
                }
            }
        }
        merge_latest_prices(&mut latest_prices, &outcome.prices);
        if let Some(mut record) = outcome.record {
            // Assign a monotonic order index so same-block txs replay in run order.
            record.tx_index = index as u32;
            records.push(record);
        }
        rows.push(outcome.row);
    }

    if let Some(writer) = cache_writer {
        match writer.finish() {
            Ok(()) => progress("classified cache updated".to_string()),
            Err(e) => eprintln!("warn: classified cache finalize failed: {e}"),
        }
    }

    progress(format!("classification finished ({total}/{total})"));
    Ok(HeadlessClassification {
        rows,
        records,
        latest_prices,
    })
}

/// Resolve block timestamps for the rows and fill `block_timestamp` + `date`.
async fn attach_dates(rows: &mut [WalletClassifyRowV4], rpc_url: &str) {
    let blocks: Vec<u64> = rows
        .iter()
        .map(|row| row.block_number)
        .filter(|block| *block != 0)
        .collect();
    let timestamps = fetch_block_timestamps(rpc_url, blocks).await;
    for row in rows.iter_mut() {
        if let Some(ts) = timestamps.get(&row.block_number) {
            row.block_timestamp = *ts;
            row.date = unix_to_ymd(*ts);
        }
    }
}

fn styled_table() -> Table {
    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::DynamicFullWidth);
    table
}

pub(crate) fn display_motifs(motifs: &str) -> &str {
    if motifs.is_empty() {
        "—"
    } else {
        motifs
    }
}

pub(crate) fn print_classify_table(rows: &[classify_tui::ClassifyRow]) {
    if rows.is_empty() {
        return;
    }
    let mut table = styled_table();
    table.set_header(vec![
        "#", "tx_hash", "intent", "fee", "received", "pnl", "motifs",
    ]);
    for (index, row) in rows.iter().enumerate().rev() {
        table.add_row(vec![
            Cell::new(index + 1),
            Cell::new(&row.hash),
            Cell::new(&row.intent),
            Cell::new(&row.fee_usd),
            Cell::new(&row.received_usd),
            Cell::new(&row.net_tx_usd),
            Cell::new(display_motifs(&row.motifs)),
        ]);
    }
    if let Some(column) = table.column_mut(0) {
        column.set_cell_alignment(CellAlignment::Right);
    }
    println!("\n{table}");
}

pub(crate) fn print_summary_table(
    summary: &BTreeMap<String, usize>,
    classified: usize,
    unclassified: usize,
    elapsed_ms: u128,
) {
    let mut table = styled_table();
    table.set_header(vec!["intent", "count"]);
    for (intent, count) in summary {
        table.add_row(vec![Cell::new(intent), Cell::new(*count)]);
    }
    if let Some(column) = table.column_mut(1) {
        column.set_cell_alignment(CellAlignment::Right);
    }
    eprintln!("\n=== Summary ===");
    eprintln!("{table}");
    eprintln!("classified: {classified}  unclassified: {unclassified}  elapsed: {elapsed_ms} ms");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    let Some(cli) = parse_cli()? else {
        return Ok(());
    };
    progress(format!(
        "start wallet={} from_block={} to_block_excl={} limit={} refresh_wallet={} refresh_txns={} verbose={}",
        cli.address,
        cli.from_block,
        cli.to_block_excl
            .map(|block| block.to_string())
            .unwrap_or_else(|| "tip".to_string()),
        cli.limit,
        cli.refresh_wallet,
        cli.refresh_txns,
        cli.verbose
    ));

    let chain_id = ChainId::Ethereum;
    let hypersync_url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let chainnodes_url = trace_rpc_url_from_env().ok_or_else(|| {
        anyhow::anyhow!(
            "trace RPC URL required (TRACE_RPC_URL, QUICKNODE_RPC_URL, or CHAINNODES_API_KEY)"
        )
    })?;
    let valuation_rpc_url = std::env::var("ETH_RPC_URL").unwrap_or_else(|_| chainnodes_url.clone());

    let store = DataStore::from_env(
        chain_id,
        &chainnodes_url,
        &hypersync_url,
        cli.refresh_txns,
        cli.refresh_wallet,
    )
    .context("open paralens datastore")?;
    progress(format!(
        "datastore root={} (default {DEFAULT_DATA_DIR}, override PARALENS_DATA_DIR)",
        store.root().display()
    ));

    progress_phase("wallet index (HyperSync)");
    let transactions = fetch_wallet_transactions(
        store.clone(),
        &cli.address,
        cli.from_block,
        cli.to_block_excl,
        cli.limit,
    )
    .await?;
    progress(format!(
        "wallet index ready: {} txs persisted under {}",
        transactions.len(),
        store.root().display()
    ));

    let to_classify = take_recent(transactions, cli.limit);
    progress(format!(
        "selected {} most recent transactions (limit {})",
        to_classify.len(),
        cli.limit
    ));

    progress_phase("setup (provider + registry)");
    progress("initializing HyperSync provider (tx+logs+traces+block); QuickNode kept for prestate balance diffs only");
    let provider = HyperSyncProvider::from_env(chain_id, Some(store.clone()))
        .map_err(|e| anyhow::anyhow!("HyperSync provider: {e}"))?;

    // Bulk-prefetch enrichment for the selected block range in one JoinAll stream,
    // so per-tx classification reads tx+logs+traces+block locally instead of
    // round-tripping Geth N×4. Bounded to the blocks we actually classify.
    if let (Some(min_block), Some(max_block)) = (
        to_classify.iter().map(|t| t.block_number).min(),
        to_classify.iter().map(|t| t.block_number).max(),
    ) {
        progress_phase("enrichment prefetch (HyperSync JoinAll)");
        match provider
            .prefetch(
                &store,
                vec![cli.address.clone()],
                min_block,
                Some(max_block + 1),
            )
            .await
        {
            Ok(n) => progress(format!(
                "enrichment prefetched: {n} tx rows over blocks {min_block}..={max_block}"
            )),
            Err(e) => progress(format!(
                "enrichment prefetch failed ({e}); falling back to per-tx HyperSync queries"
            )),
        }
    }
    progress("loading semantic registry");
    let registry = load_default_registry()?;
    progress(format!(
        "registry loaded snapshot={} contracts={} events={} selectors={}",
        registry.snapshot().id,
        registry.snapshot().contracts.len(),
        registry.snapshot().events.len(),
        registry.snapshot().selectors.len()
    ));
    let persistence = Persistence::from_env().await?;
    if persistence.is_some() {
        progress("Postgres persistence enabled (DATABASE_URL)");
    }

    if let Some(report_dir) = &cli.report_dir {
        progress_phase(format!(
            "report mode ({} txs → {})",
            to_classify.len(),
            report_dir.display()
        ));
        // Bracket the replay with a wallet_runs row so a run that dies
        // mid-flight is visible as `running` with no completed_at.
        let run_id = match &persistence {
            Some(persistence) => {
                let from_block = to_classify.iter().map(|t| t.block_number).min().unwrap_or(0);
                let to_block_excl = to_classify.iter().map(|t| t.block_number).max().map(|b| b + 1);
                Some(
                    persistence
                        .begin_wallet_run(
                            &cli.address,
                            chain_id.as_u64(),
                            from_block,
                            to_block_excl,
                            None,
                        )
                        .await?,
                )
            }
            None => None,
        };
        let classified_cache_path = cli
            .classified_cache
            .then(|| report_dir.join(CLASSIFIED_CACHE_FILE));
        let HeadlessClassification {
            mut rows,
            records,
            latest_prices,
        } = classify_rows_headless(
            &to_classify,
            &cli.address,
            &provider,
            &registry,
            &valuation_rpc_url,
            chain_id,
            cli.verbose,
            classified_cache_path.as_deref(),
        )
        .await?;

        // Multi-transaction PnL: replay the wallet's outcomes through the
        // accounting engine and mark open lots to the latest on-chain prices.
        let wallet_address = cli.address.parse::<Address>().ok();
        if let (Some(persistence), Some(wallet)) = (&persistence, wallet_address) {
            for record in &records {
                persistence
                    .persist_replay_record(Some(wallet), record)
                    .await?;
            }
            progress(format!("persisted {} tx outcomes", records.len()));
        }

        let pnl = match wallet_address {
            Some(wallet) => Some(compute_portfolio_pnl(
                wallet,
                chain_id.as_u64(),
                records,
                latest_prices,
            )),
            None => None,
        };
        if let Some(pnl) = &pnl {
            progress(format!(
                "portfolio pnl: realized={} unrealized={} ({} disposals)",
                pnl.realized_usd.text, pnl.unrealized_usd.text, pnl.realized_disposals
            ));
            if let Some(persistence) = &persistence {
                let written = persistence
                    .persist_realization_events(chain_id.as_u64(), &pnl.realized_events)
                    .await?;
                progress(format!("persisted {written} realization events"));
            }
        }

        progress_phase("block dates");
        progress("resolving block timestamps via RPC");
        attach_dates(&mut rows, &valuation_rpc_url).await;

        progress_phase("write report");
        let generated = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| unix_to_ymd(d.as_secs()))
            .unwrap_or_default();
        let meta = ReportMeta {
            wallet: cli.address.clone(),
            chain: "Ethereum Mainnet".to_string(),
            generated,
        };
        let paths =
            write_report(report_dir, &meta, &rows, pnl.as_ref()).context("write wallet report")?;

        let mut registry_acc = RegistryCandidateAccumulator::new(&cli.address);
        for row in &rows {
            registry_acc.record_row(row);
        }
        if let Some(candidates_path) = write_registry_candidates(report_dir, &registry_acc)
            .context("write registry candidates")?
        {
            eprintln!(
                "fetch_wallet: registry candidates written\n  YAML: {}",
                candidates_path.display()
            );
        }

        eprintln!(
            "fetch_wallet: report written\n  CSV:           {}\n  HTML:          {}\n  Intel JSON:    {}\n  Intel brief:   {}\n  Analytics:     {}\n  Episodes CSV:  {}\n  AI prompt:     {}\n  {} txs, {} flagged for review",
            paths.csv.display(),
            paths.html.display(),
            paths.intel_json.display(),
            paths.intel_brief.display(),
            paths.analytics_html.display(),
            paths.episodes_csv.display(),
            paths.ai_prompt.display(),
            rows.len(),
            paralens_wallet::presentation::report::review_queue(&rows).len(),
        );
        if let (Some(persistence), Some(run_id)) = (&persistence, run_id) {
            persistence.complete_wallet_run(run_id, "completed").await?;
        }
        return Ok(());
    }

    let result = run_classification(
        &cli.address,
        &to_classify,
        &provider,
        &registry,
        &valuation_rpc_url,
        chain_id,
        cli.resume_classify,
        cli.verbose,
    )
    .await?;

    if io::stdout().is_terminal() {
        eprintln!(
            "\nclassified: {}  unclassified: {}  intent_kinds: {}  elapsed: {} ms{}",
            result.rows.len(),
            result.unclassified_count,
            result.summary.len(),
            result.elapsed_ms,
            if result.stopped_early {
                "  (stopped early — use --resume-classify to continue)"
            } else {
                ""
            }
        );
    }

    Ok(())
}
