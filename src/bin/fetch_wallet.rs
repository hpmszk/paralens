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
//!   CHAINNODES_API_KEY or TRACE_RPC_URL (Chainnodes)
//!   HYPERSYNC_URL (optional)
//!   PARALENS_DATA_DIR (optional)

#[path = "fetch_wallet/classify_tui.rs"]
mod classify_tui;

#[path = "query.rs"]
mod query;

use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Write};
use std::sync::Arc;
use std::time::Instant;

use alloy_primitives::B256;
use anyhow::Context;
use classify_tui::run_classification;
use comfy_table::modifiers::UTF8_ROUND_CORNERS;
use comfy_table::presets::UTF8_FULL;
use comfy_table::{Cell, CellAlignment, ContentArrangement, Table};
use hypersync_client::{Client, StreamConfig};
use paralens::datastore::{
    dedupe_wallet_transactions, wallet_txs_from_stored_chunk, DataStore, HyperSyncWalletManifest,
    StoredHyperSyncChunk, DEFAULT_DATA_DIR, SCHEMA_VERSION,
};
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l2_ledger::build_tvfg;
use paralens::l3_structure::build_l3_structure;
use paralens::l4_meaning::{build_l4_meaning_from_evidence, L4BuildOptions, L4Meaning};
use paralens::l5_composition::{compose_intents, Intent, IntentKind};
use paralens::process_transaction_full;
use paralens::reconstruction::ingestion::{ChainId, ChainProvider, ChainnodesProvider};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::ExecutionOutcome;
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl};
use query::{
    hypersync_chunk_stats, take_recent, unique_wallet_transaction_count, wallet_index_query,
    wallet_transactions_from_response, WalletTxRef,
};

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const DEFAULT_LIMIT: usize = 1000;

fn progress(message: impl AsRef<str>) {
    eprintln!("fetch_wallet: {}", message.as_ref());
    let _ = io::stderr().flush();
}

struct Cli {
    address: String,
    from_block: u64,
    to_block_excl: Option<u64>,
    limit: usize,
    refresh_wallet: bool,
    refresh_txns: bool,
    resume_classify: bool,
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

Wallet list uses a lightweight HyperSync stream (newest-first) with per-chunk progress.
Classification uses a live Ratatui TUI (newest first): a copy all, c copy hash, p pause, s save & stop, q quit.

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
            "--address" | "--wallet" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--address requires a wallet address"))?;
                positionals.push(normalize_address(v));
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

fn load_wallet_index_from_store(
    store: &DataStore,
    query_id: &str,
    limit: usize,
) -> anyhow::Result<Option<Vec<WalletTxRef>>> {
    if let Some(txs) = store
        .load_hypersync_wallet_result(query_id)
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
        .context("load hypersync manifest")?;
    let Some(manifest) = manifest else {
        return Ok(None);
    };
    if !manifest.completed {
        return Ok(None);
    }

    let indices = store
        .list_hypersync_chunk_indices(query_id)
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
    if let Some(txs) = load_wallet_index_from_store(store.as_ref(), &query_id, limit)? {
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
        .context("store hypersync manifest")?;

    Ok(transactions)
}

fn load_default_registry() -> anyhow::Result<RegistryResolverImpl> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    let snapshot = load_registry_from_yaml(&path)
        .with_context(|| format!("loading registry at {}", path.display()))?;
    Ok(RegistryResolverImpl::new(snapshot))
}

pub(crate) struct ClassifyOutcome {
    intent: String,
    motifs: String,
    unclassified: bool,
}

pub(crate) async fn classify_transaction<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    tx_hash: B256,
    chain_id: ChainId,
) -> ClassifyOutcome {
    match classify_transaction_inner(provider, registry, tx_hash, chain_id).await {
        Ok(outcome) => outcome,
        Err(err) => ClassifyOutcome {
            intent: format!("error: {err:#}"),
            motifs: String::new(),
            unclassified: true,
        },
    }
}

async fn classify_transaction_inner<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    tx_hash: B256,
    chain_id: ChainId,
) -> anyhow::Result<ClassifyOutcome> {
    let (reconstruction, attribution) = process_transaction_full(provider, tx_hash)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let tx_reverted = matches!(reconstruction.outcome, ExecutionOutcome::Reverted { .. });

    let evidence = Evidence::from_parts(
        EvidenceTx {
            hash: tx_hash,
            from: attribution
                .frames
                .first()
                .map(|frame| frame.from)
                .unwrap_or_default(),
            to: attribution.frames.first().and_then(|frame| frame.to),
            chain_id: chain_id.as_u64(),
            block_number: reconstruction.block_number,
        },
        reconstruction.movements,
        &attribution,
    );

    let tvfg = build_tvfg(&evidence)?;
    let l3 = build_l3_structure(&evidence, &tvfg);
    let l4_meaning = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        registry,
        &L4BuildOptions {
            registry_snapshot_id: registry.snapshot().id.clone(),
            tx_reverted,
        },
    );
    let intents = compose_intents(&l4_meaning, &l3.attribution, &evidence, 1);
    Ok(classification_from_intents(&intents, &l4_meaning))
}

fn format_motifs_compact(l4: &L4Meaning) -> String {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for motif in &l4.motifs {
        *kinds.entry(format!("{:?}", motif.kind)).or_default() += 1;
    }
    kinds
        .into_iter()
        .map(|(kind, count)| {
            if count > 1 {
                format!("{kind}×{count}")
            } else {
                kind
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn classification_from_intents(intents: &[Intent], l4: &L4Meaning) -> ClassifyOutcome {
    let motifs = format_motifs_compact(l4);
    if intents.is_empty() {
        return ClassifyOutcome {
            intent: "unclassified".to_string(),
            motifs,
            unclassified: true,
        };
    }

    let labels: Vec<String> = intents
        .iter()
        .map(|intent| format!("{:?}", intent.kind))
        .collect();
    let unclassified = intents
        .iter()
        .all(|intent| intent.kind == IntentKind::UnknownComplexFlow);

    ClassifyOutcome {
        intent: labels.join(" + "),
        motifs,
        unclassified,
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
    table.set_header(vec!["#", "tx_hash", "intent", "motifs"]);
    for (index, row) in rows.iter().enumerate().rev() {
        table.add_row(vec![
            Cell::new(index + 1),
            Cell::new(&row.hash),
            Cell::new(&row.intent),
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
        "start wallet={} from_block={} to_block_excl={} limit={} refresh_wallet={} refresh_txns={}",
        cli.address,
        cli.from_block,
        cli.to_block_excl
            .map(|block| block.to_string())
            .unwrap_or_else(|| "tip".to_string()),
        cli.limit,
        cli.refresh_wallet,
        cli.refresh_txns
    ));

    let chain_id = ChainId::Ethereum;
    let hypersync_url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let chainnodes_url = trace_rpc_url_from_env()
        .ok_or_else(|| anyhow::anyhow!("CHAINNODES_API_KEY or TRACE_RPC_URL required"))?;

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

    let transactions = fetch_wallet_transactions(
        store.clone(),
        &cli.address,
        cli.from_block,
        cli.to_block_excl,
        cli.limit,
    )
    .await?;
    eprintln!(
        "fetch_wallet: wallet index ready ({} txs, persisted under {})",
        transactions.len(),
        store.root().display()
    );

    let to_classify = take_recent(transactions, cli.limit);
    eprintln!(
        "fetch_wallet: classifying {} most recent transactions (limit {})",
        to_classify.len(),
        cli.limit
    );

    progress("initializing Chainnodes provider (RPC/trace reads use datastore)");
    let provider = ChainnodesProvider::from_env_with_store(chain_id, Some(store))
        .map_err(|e| anyhow::anyhow!("Chainnodes provider: {e}"))?;
    progress("loading semantic registry");
    let registry = load_default_registry()?;
    progress(format!(
        "registry loaded snapshot={} contracts={} events={} selectors={}",
        registry.snapshot().id,
        registry.snapshot().contracts.len(),
        registry.snapshot().events.len(),
        registry.snapshot().selectors.len()
    ));

    let result = run_classification(
        &cli.address,
        &to_classify,
        &provider,
        &registry,
        chain_id,
        cli.resume_classify,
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
