//! `chain_worker` — the chain-scoped Smart Money pipeline in one binary.
//!
//! Point it at a mainnet block slice and it runs the whole spine end-to-end:
//!
//! 1. **Ingest** — one chain-scoped HyperSync `JoinAll` stream (every tx + logs +
//!    traces + block for the range), persisted to the Parquet/S3 L0 cache. No
//!    per-tx trace RPC.
//! 2. **Classify** — full L0–L6 on every transaction via
//!    [`classify_transaction`], in canonical block order. Prestate RPC is skipped
//!    by default (fee-on-transfer/rebase refusals surface for async backfill).
//! 3. **Warehouse** — project each row to a [`TxFact`] and write through a
//!    [`TxFactSink`] (Postgres when `DATABASE_URL` is set, else a local JSONL
//!    file). Persist replay records to `tx_outcomes`.
//! 4. **Materialize** — group by signer, run the wallet engine
//!    ([`analyze_wallet`]) per wallet, upsert profiles, and emit a sellable-PnL
//!    smart-money leaderboard.
//!
//! Runs locally with no Postgres/S3 (everything falls back to files); cloud
//! backends are pure config (`PARALENS_STORAGE_BACKEND`, `DATABASE_URL`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use alloy_primitives::B256;
use anyhow::Context;
use futures::stream::{FuturesUnordered, StreamExt};

use paralens::datastore::{DataStore, WalletTxRef, DEFAULT_DATA_DIR};
use paralens::economic_valuation::build_price_snapshot_for_assets;
use paralens::l6_economic::policy::PriceSnapshot;
use paralens::reconstruction::ingestion::{ChainId, ChainProvider, HyperSyncProvider};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::AssetId;
use paralens::registry::{load_embedded_registry, RegistryResolverImpl};

use paralens_wallet::classify::classify_transaction_priced;
use paralens_wallet::persistence::Persistence;
use paralens_wallet::position_accounting::ReplayRecord;
use paralens_wallet::presentation::intel_row::{WalletClassifyRowV4, WalletRowContext};
use paralens_wallet::presentation::report::{unix_to_ymd, ReportMeta};
use paralens_wallet::sink::{LocalFactSink, PostgresFactSink, TxFact, TxFactSink};
use paralens_wallet::smart_money::{build_chain_smart_money, SmartMoneyEntry};
use paralens_wallet::wallet_engine::{analyze_wallet, WalletAnalysis, WalletAnalyzeOptions};

struct Args {
    from_block: u64,
    to_block_excl: u64,
    chain: ChainId,
    out_dir: PathBuf,
    leaderboard_limit: usize,
    prestate: bool,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut from_block = None;
    let mut to_block_excl = None;
    let mut chain = ChainId::Ethereum;
    let mut out_dir = PathBuf::from("tmp/chain-slice");
    let mut leaderboard_limit = 100usize;
    let mut prestate = false;

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--from-block" => {
                from_block = Some(it.next().context("--from-block needs a value")?.parse()?)
            }
            "--to-block" => {
                to_block_excl = Some(it.next().context("--to-block needs a value")?.parse()?)
            }
            "--chain" => {
                let raw = it.next().context("--chain needs a value")?;
                chain = ChainId::parse(&raw).context("invalid --chain")?;
            }
            "--out" => out_dir = PathBuf::from(it.next().context("--out needs a value")?),
            "--limit" => leaderboard_limit = it.next().context("--limit needs a value")?.parse()?,
            "--prestate" => prestate = true,
            "-h" | "--help" => {
                eprintln!(
                    "usage: chain_worker --from-block N --to-block M [--chain ethereum] \
                     [--out DIR] [--limit 100] [--prestate]"
                );
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }

    let from_block = from_block.context("--from-block is required")?;
    let to_block_excl = to_block_excl.context("--to-block is required (exclusive)")?;
    anyhow::ensure!(
        to_block_excl > from_block,
        "--to-block must be > --from-block"
    );
    Ok(Args {
        from_block,
        to_block_excl,
        chain,
        out_dir,
        leaderboard_limit,
        prestate,
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let args = parse_args()?;
    std::fs::create_dir_all(&args.out_dir).context("create --out dir")?;

    let hypersync_url = std::env::var("HYPERSYNC_URL")
        .unwrap_or_else(|_| args.chain.default_hypersync_url().to_string());
    // Pricing/valuation RPC (optional). Facts still write when absent — pricing
    // simply degrades to unpriced, and PnL is backfilled later.
    let price_rpc_url = std::env::var("ETH_RPC_URL")
        .ok()
        .or_else(trace_rpc_url_from_env)
        .unwrap_or_default();

    let store = DataStore::from_env(args.chain, &price_rpc_url, &hypersync_url, false, false)
        .context("open paralens datastore")?;
    eprintln!(
        "datastore root={} (default {DEFAULT_DATA_DIR}, override PARALENS_DATA_DIR)",
        store.root().display()
    );

    let registry = Arc::new(load_embedded_registry().context("load embedded registry")?);
    let provider = Arc::new(
        HyperSyncProvider::from_env(args.chain, Some(store.clone()))
            .context("build HyperSync provider (needs ENVIO_API_TOKEN)")?,
    );

    // ---- 1. Ingest -------------------------------------------------------
    eprintln!(
        "[ingest] chain-prefetch blocks {}..{}",
        args.from_block, args.to_block_excl
    );
    let indexed = provider
        .chain_prefetch(&store, args.from_block, Some(args.to_block_excl))
        .await
        .context("chain L0 prefetch")?;
    let tx_refs = provider
        .chain_tx_index(&store, args.from_block, Some(args.to_block_excl))
        .await;
    let timestamps = provider
        .chain_block_timestamps(&store, args.from_block, Some(args.to_block_excl))
        .await;
    eprintln!("[ingest] {indexed} txs across {} blocks", timestamps.len());

    // ---- 2a. Batch pricing: price the whole window ONCE ------------------
    // The single biggest cost of per-tx analysis is L6 pricing RPC. Instead of
    // firing pool/feed `eth_call`s for every transaction, collect every ERC-20
    // that moved in the window (zero-RPC, from cached transfer logs) and price
    // them all in one bounded burst, then inject that snapshot into every tx.
    let price_snapshot: Option<Arc<PriceSnapshot>> = if price_rpc_url.is_empty() {
        eprintln!("[price] disabled (set ETH_RPC_URL for PnL) — fast structural pass");
        None
    } else {
        let tokens = provider
            .chain_erc20_assets(&store, args.from_block, Some(args.to_block_excl))
            .await;
        let mut assets: Vec<AssetId> = Vec::with_capacity(tokens.len() + 1);
        assets.push(AssetId::NativeEth);
        assets.extend(tokens.into_iter().map(AssetId::Erc20));
        let price_block = args.to_block_excl.saturating_sub(1);
        eprintln!(
            "[price] batch-pricing {} assets once at block {price_block}",
            assets.len()
        );
        match build_price_snapshot_for_assets(
            &price_rpc_url,
            args.chain.as_u64(),
            price_block,
            &assets,
            registry.as_ref(),
        )
        .await
        {
            Ok(s) => {
                eprintln!(
                    "[price] {} of {} assets priced",
                    s.prices.len(),
                    assets.len()
                );
                Some(Arc::new(s))
            }
            Err(e) => {
                eprintln!("[price] batch snapshot failed: {e} — continuing unpriced");
                None
            }
        }
    };

    // ---- 2b. Classify (parallel, zero per-tx pricing RPC) ----------------
    let concurrency = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(8);
    let (rows, records) = classify_slice(
        provider.clone(),
        registry.clone(),
        price_snapshot.clone(),
        args.chain,
        &tx_refs,
        &timestamps,
        args.prestate,
        concurrency,
    )
    .await;
    // Latest prices for PnL marking = the batch snapshot (identical across txs).
    let latest_prices = price_snapshot
        .as_ref()
        .map(|s| s.prices.clone())
        .unwrap_or_default();
    eprintln!(
        "[classify] {} rows classified ({concurrency} workers)",
        rows.len()
    );

    // ---- 3. Warehouse ----------------------------------------------------
    let persistence = Persistence::from_env().await?;
    let facts: Vec<TxFact> = rows
        .iter()
        .map(|row| TxFact::from_row(args.chain.as_u64(), row))
        .collect();

    let sink: Box<dyn TxFactSink> = match &persistence {
        Some(p) => Box::new(PostgresFactSink::new(p.pool().clone())),
        None => Box::new(LocalFactSink::create(args.out_dir.join("tx_facts.jsonl"))?),
    };
    let written = sink.write_batch(&facts).await.context("write tx_facts")?;
    eprintln!(
        "[warehouse] {written} facts → {}",
        if persistence.is_some() {
            "postgres tx_facts".to_string()
        } else {
            args.out_dir.join("tx_facts.jsonl").display().to_string()
        }
    );

    if let Some(p) = &persistence {
        let run_id = p
            .begin_wallet_run(
                "chain",
                args.chain.as_u64(),
                args.from_block,
                Some(args.to_block_excl),
                None,
            )
            .await
            .ok();
        for record in &records {
            let _ = p.persist_replay_record(None, record).await;
        }
        if let Some(id) = run_id {
            let _ = p.complete_wallet_run(id, "completed").await;
        }
    }

    // ---- 4. Materialize wallet profiles + leaderboard --------------------
    let analyses =
        materialize_wallets(&rows, &records, &latest_prices, args.chain, &persistence).await;
    eprintln!("[materialize] {} wallet profiles", analyses.len());

    let leaderboard = build_chain_smart_money(&analyses, args.leaderboard_limit);
    write_leaderboard(&args.out_dir, &leaderboard)?;
    eprintln!(
        "[leaderboard] top {} smart-money wallets → {}",
        leaderboard.len(),
        args.out_dir.join("smart_money.json").display()
    );
    print_top(&leaderboard);

    Ok(())
}

/// Classify every tx in the slice **in parallel** across `concurrency` worker
/// tasks, each owning a shard of the work list. Pricing never hits per-tx RPC:
/// an injected `snapshot` prices from the pre-built window snapshot, or (when
/// `None`) pricing is skipped entirely. Returns rows (dates attached zero-RPC)
/// and replay records, both in canonical `(block, tx_index)` order.
#[allow(clippy::too_many_arguments)]
async fn classify_slice(
    provider: Arc<HyperSyncProvider>,
    registry: Arc<RegistryResolverImpl>,
    snapshot: Option<Arc<PriceSnapshot>>,
    chain: ChainId,
    tx_refs: &[WalletTxRef],
    timestamps: &BTreeMap<u64, u64>,
    prestate: bool,
    concurrency: usize,
) -> (Vec<WalletClassifyRowV4>, Vec<ReplayRecord>) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let concurrency = concurrency.max(1);
    let total = tx_refs.len();
    // Round-robin shard so heavy transactions spread evenly across workers.
    let mut shards: Vec<Vec<WalletTxRef>> = (0..concurrency).map(|_| Vec::new()).collect();
    for (i, r) in tx_refs.iter().enumerate() {
        shards[i % concurrency].push(r.clone());
    }

    let done = Arc::new(AtomicUsize::new(0));
    let mut tasks = FuturesUnordered::new();
    for shard in shards {
        let provider = provider.clone();
        let registry = registry.clone();
        let snapshot = snapshot.clone();
        let done = done.clone();
        tasks.push(tokio::spawn(async move {
            let mut rows = Vec::with_capacity(shard.len());
            let mut records = Vec::with_capacity(shard.len());
            for tx_ref in shard {
                let tx_hash: B256 = match tx_ref.hash.parse() {
                    Ok(h) => h,
                    Err(_) => continue,
                };
                // Prestate stays gated: skipped unless requested. FoT/rebase
                // refusals surface in warnings for an async backfill pass.
                let balance_diff = if prestate {
                    provider.fetch_prestate_diff(tx_hash).await.unwrap_or(None)
                } else {
                    None
                };
                let ctx = WalletRowContext {
                    wallet_address: String::new(),
                    tx_index: tx_ref.tx_index,
                };
                let outcome = classify_transaction_priced(
                    provider.as_ref(),
                    registry.as_ref(),
                    "",
                    snapshot.as_deref(),
                    tx_hash,
                    chain,
                    ctx,
                    balance_diff,
                    None,
                )
                .await;
                if let Some(mut record) = outcome.record {
                    record.tx_index = tx_ref.tx_index;
                    records.push(record);
                }
                rows.push(outcome.row);
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n % 2000 == 0 {
                    eprintln!("[classify] {n}/{total}");
                }
            }
            (rows, records)
        }));
    }

    let mut all_rows = Vec::with_capacity(total);
    let mut all_records = Vec::with_capacity(total);
    while let Some(res) = tasks.next().await {
        if let Ok((rows, records)) = res {
            all_rows.extend(rows);
            all_records.extend(records);
        }
    }

    // Attach dates (zero-RPC) and restore canonical order.
    for row in all_rows.iter_mut() {
        if let Some(ts) = timestamps.get(&row.block_number) {
            row.block_timestamp = *ts;
            row.date = unix_to_ymd(*ts);
        }
    }
    all_rows.sort_by_key(|r| (r.block_number, r.tx_index.parse::<u32>().unwrap_or(0)));
    all_records.sort_by(|a, b| (a.block_number, a.tx_index).cmp(&(b.block_number, b.tx_index)));
    (all_rows, all_records)
}

/// Group the slice by signer and run the wallet engine per wallet. Upserts each
/// profile into Postgres when available; always returns the analyses for ranking.
async fn materialize_wallets(
    rows: &[WalletClassifyRowV4],
    records: &[ReplayRecord],
    latest_prices: &BTreeMap<
        paralens::l2_ledger::tvfg::LaneId,
        paralens::l6_economic::policy::PinnedPrice,
    >,
    chain: ChainId,
    persistence: &Option<Persistence>,
) -> Vec<WalletAnalysis> {
    // hash → record, to attach each signer's records without re-replaying.
    let record_by_hash: BTreeMap<&str, &ReplayRecord> = records
        .iter()
        .map(|r| (r.report_hash.as_str(), r))
        .collect();

    // signer → its rows.
    let mut by_signer: BTreeMap<String, Vec<&WalletClassifyRowV4>> = BTreeMap::new();
    for row in rows {
        let signer = row.signer.trim().to_ascii_lowercase();
        if signer.is_empty() {
            continue;
        }
        by_signer.entry(signer).or_default().push(row);
    }

    let opts = WalletAnalyzeOptions {
        chain_id: chain.as_u64(),
        latest_prices: latest_prices.clone(),
    };

    let mut analyses = Vec::with_capacity(by_signer.len());
    for (signer, signer_rows) in by_signer {
        let owned_rows: Vec<WalletClassifyRowV4> =
            signer_rows.iter().map(|r| (*r).clone()).collect();
        let signer_records: Vec<ReplayRecord> = owned_rows
            .iter()
            .filter_map(|row| record_by_hash.get(row.hash.as_str()).map(|r| (*r).clone()))
            .collect();
        let meta = ReportMeta {
            wallet: signer.clone(),
            chain: chain.slug().to_string(),
            generated: now_iso(),
        };
        let analysis = analyze_wallet(&meta, &owned_rows, &signer_records, &opts);
        if let Some(p) = persistence {
            let _ = p.upsert_wallet_profile(chain.as_u64(), &analysis).await;
        }
        analyses.push(analysis);
    }
    analyses
}

fn write_leaderboard(out_dir: &std::path::Path, entries: &[SmartMoneyEntry]) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(entries)?;
    std::fs::write(out_dir.join("smart_money.json"), json).context("write smart_money.json")?;
    Ok(())
}

fn print_top(entries: &[SmartMoneyEntry]) {
    for (i, e) in entries.iter().take(10).enumerate() {
        let pnl = e
            .total_pnl_usd
            .map(|v| format!("${v:.0}"))
            .unwrap_or_else(|| "—".to_string());
        eprintln!(
            "  {:>2}. {} {} conf={} txs={} pnl={}",
            i + 1,
            e.wallet,
            e.kind.as_str(),
            e.confidence_pct,
            e.tx_count,
            pnl
        );
    }
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    unix_to_ymd(secs)
}
