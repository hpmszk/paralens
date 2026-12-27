//! The pipeline commands: extract, decode, features, jobs, feed, warehouse,
//! serve, x402. See `docs/architecture/operations.md` for the order they run in.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alloy_primitives::{Address, Bytes};
use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand, ValueEnum};
use paralens_extract::rpc::{JsonRpc, RpcSource, TraceMode};
use paralens_extract::Source;
use paralens_facts::{BlockRange, FactStore, Table};
use paralens_telemetry::Registry;

#[derive(Args, Clone)]
pub struct DataArgs {
    /// Data root (facts, decoded, features, findings, feeds).
    #[arg(long, env = "PARALENS_DATA_DIR", default_value = ".paralens_data")]
    pub data_dir: PathBuf,
    #[arg(long, default_value_t = 1)]
    pub chain_id: u64,
}

impl DataArgs {
    fn store(&self, width: Option<u64>) -> Result<FactStore> {
        FactStore::open(&self.data_dir, self.chain_id, width).context("opening the fact store")
    }
}

#[derive(Args, Clone)]
pub struct RangeArgs {
    /// First block (inclusive).
    #[arg(long)]
    pub from: u64,
    /// Last block (exclusive).
    #[arg(long)]
    pub to: u64,
}

impl RangeArgs {
    fn range(&self) -> Result<BlockRange> {
        if self.to <= self.from {
            bail!("--to must be greater than --from");
        }
        Ok(BlockRange::new(self.from, self.to))
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SourceKind {
    /// JSON-RPC: blocks, receipts (logs) and, when the endpoint traces, traces.
    Rpc,
    /// Envio HyperSync (needs ENVIO_API_TOKEN); heads from the RPC.
    Hypersync,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Traces {
    Auto,
    Required,
    Off,
}

#[derive(Args, Clone)]
pub struct SourceArgs {
    #[arg(long, value_enum, default_value = "rpc")]
    pub source: SourceKind,
    /// JSON-RPC endpoint. Defaults to ETH_RPC_URL (1) or BASE_RPC_URL (8453).
    #[arg(long, hide_env_values = true)]
    pub rpc_url: Option<String>,
    #[arg(long, value_enum, default_value = "auto")]
    pub traces: Traces,
    #[arg(long, default_value_t = 8)]
    pub concurrency: usize,
}

#[derive(Subcommand)]
pub enum ExtractCommand {
    /// Fill finalized partitions in a block range. Skips partitions already complete.
    Backfill {
        #[command(flatten)]
        data: DataArgs,
        #[command(flatten)]
        range: RangeArgs,
        #[command(flatten)]
        source: SourceArgs,
        /// Partition width for a new store (fixed in layout.json once set).
        #[arg(long)]
        width: Option<u64>,
    },
    /// Follow the chain tip: provisional blocks, reorg walk-back, finalized compaction.
    Follow {
        #[command(flatten)]
        data: DataArgs,
        #[command(flatten)]
        source: SourceArgs,
        #[arg(long)]
        width: Option<u64>,
        #[arg(long, default_value_t = 4)]
        interval_secs: u64,
        /// Serve Prometheus metrics here.
        #[arg(long)]
        metrics_addr: Option<std::net::SocketAddr>,
        /// Stop after this many seconds (0 = run until Ctrl-C).
        #[arg(long, default_value_t = 0)]
        stop_after_secs: u64,
    },
    /// Import cryo Parquet output (blocks, transactions, logs, traces, contracts).
    ImportCryo {
        #[command(flatten)]
        data: DataArgs,
        dir: PathBuf,
        #[arg(long)]
        width: Option<u64>,
    },
    /// Check a BigQuery dataset has every column the BigQuery source needs.
    BigquerySchema {
        /// GCP project billed for the query.
        #[arg(long, env = "BIGQUERY_PROJECT")]
        project: String,
        #[arg(long, default_value = "bigquery-public-data.crypto_ethereum")]
        dataset: String,
    },
    /// Check the stored chain: partitions link by parent hash, no gaps.
    Verify {
        #[command(flatten)]
        data: DataArgs,
    },
}

#[derive(Subcommand)]
pub enum FeaturesCommand {
    /// Build the feature tables for every whole partition in a range.
    Build {
        #[command(flatten)]
        data: DataArgs,
        #[command(flatten)]
        range: RangeArgs,
    },
}

#[derive(Subcommand)]
pub enum JobsCommand {
    /// Run a job version over every whole partition in a range.
    Run {
        /// `classify.rules` or `classify.behaviour`.
        #[arg(long)]
        job: String,
        #[command(flatten)]
        data: DataArgs,
        #[command(flatten)]
        range: RangeArgs,
        /// RPC for code reads at finalized blocks (behaviour job only).
        #[arg(long, hide_env_values = true)]
        rpc_url: Option<String>,
    },
    /// List jobs and their current versions.
    List,
}

#[derive(Subcommand)]
pub enum FeedCommand {
    /// Build one UTC day's family feed from the store and the served findings.
    Build {
        #[command(flatten)]
        data: DataArgs,
        #[arg(long)]
        date: String,
        #[arg(long, default_value = "serving.json")]
        serving: PathBuf,
    },
}

#[derive(Args, Clone)]
pub struct ClickHouseArgs {
    #[arg(
        long,
        env = "CLICKHOUSE_URL",
        hide_env_values = true,
        default_value = "http://localhost:8123"
    )]
    pub url: String,
    #[arg(long, env = "CLICKHOUSE_DATABASE", default_value = "paralens")]
    pub database: String,
    #[arg(long, env = "CLICKHOUSE_USER")]
    pub user: Option<String>,
    #[arg(long, env = "CLICKHOUSE_PASSWORD", hide_env_values = true)]
    pub password: Option<String>,
}

#[derive(Subcommand)]
pub enum WarehouseCommand {
    /// Print the ClickHouse schema.
    Ddl {
        #[arg(long, default_value_t = 1)]
        chain_id: u64,
        #[arg(long, default_value = "paralens")]
        database: String,
    },
    /// Create the schema and load every stored partition and served finding, once.
    Load {
        #[command(flatten)]
        data: DataArgs,
        #[command(flatten)]
        clickhouse: ClickHouseArgs,
        #[arg(long, default_value = "serving.json")]
        serving: PathBuf,
    },
}

#[derive(Args)]
pub struct ServeArgs {
    #[arg(long, env = "PARALENS_ADDR", default_value = "127.0.0.1:8080")]
    pub addr: std::net::SocketAddr,
    #[arg(long, env = "PARALENS_DATA_DIR", default_value = ".paralens_data")]
    pub data_dir: PathBuf,
    #[arg(long, default_value = "serving.json")]
    pub serving: PathBuf,
    #[arg(long, default_value = "eval/baseline.json")]
    pub eval: PathBuf,
    /// Comma-separated Origins allowed on /mcp.
    #[arg(long, env = "PARALENS_ALLOWED_ORIGINS", default_value = "")]
    pub allowed_origins: String,
    /// Directory `paralens twins follow` writes; turns on `check_recipient`.
    #[arg(long, env = "PARALENS_TWINS_DIR")]
    pub twins_dir: Option<PathBuf>,
    /// Free-route requests per minute per IP (0 = unlimited).
    #[arg(long, env = "PARALENS_RATE_LIMIT", default_value_t = 60)]
    pub rate_limit: u32,
    /// Concurrent transaction analyses (each one is a full trace).
    #[arg(long, env = "PARALENS_TX_CONCURRENCY", default_value_t = 4)]
    pub tx_concurrency: usize,
    /// Trust X-Forwarded-For from a local reverse proxy for the per-IP limit.
    #[arg(long, env = "PARALENS_TRUST_PROXY")]
    pub trust_proxy: bool,
    /// Serve paid routes without x402 (development only).
    #[arg(long, env = "PARALENS_ALLOW_UNPAID")]
    pub allow_unpaid: bool,
}

#[derive(Subcommand)]
pub enum X402Command {
    /// Check the facilitator supports the configured network and the asset's
    /// EIP-712 domain on chain matches what the server will advertise.
    Check,
    /// Revenue, outcomes and payers from the payment ledger.
    Report {
        #[arg(long, default_value = ".paralens_data/payments/ledger.jsonl")]
        ledger: PathBuf,
    },
}

pub fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("PARALENS_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr);
    if std::env::var("PARALENS_LOG_FORMAT").as_deref() == Ok("json") {
        builder.json().init();
    } else {
        builder.init();
    }
}

fn multi_thread() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("starting the async runtime")
}

/// The RPC URL for a chain: the flag, else the chain's env var. Never printed.
pub fn rpc_url(chain_id: u64, flag: Option<&String>) -> Result<String> {
    if let Some(u) = flag {
        return Ok(u.clone());
    }
    let var = match chain_id {
        1 => "ETH_RPC_URL",
        8453 => "BASE_RPC_URL",
        84532 => "BASE_SEPOLIA_RPC_URL",
        other => bail!("chain {other}: pass --rpc-url"),
    };
    std::env::var(var).with_context(|| format!("{var} is not set; pass --rpc-url"))
}

async fn connect_source(chain_id: u64, args: &SourceArgs) -> Result<Box<dyn Source>> {
    let url = rpc_url(chain_id, args.rpc_url.as_ref())?;
    Ok(match args.source {
        SourceKind::Rpc => {
            let mode = match args.traces {
                Traces::Auto => TraceMode::Auto,
                Traces::Required => TraceMode::Required,
                Traces::Off => TraceMode::Off,
            };
            Box::new(RpcSource::connect(&url, chain_id, mode, args.concurrency).await?)
        }
        SourceKind::Hypersync => {
            let token = std::env::var("ENVIO_API_TOKEN")
                .ok()
                .filter(|t| !t.is_empty())
                .context("ENVIO_API_TOKEN is not set")?;
            let traces = !matches!(args.traces, Traces::Off);
            let hs = paralens_extract::hypersync::default_url(chain_id, traces)
                .context("no HyperSync endpoint for this chain")?;
            Box::new(
                paralens_extract::hypersync::HyperSyncSource::connect(
                    hs, token, &url, chain_id, traces,
                )
                .await?,
            )
        }
    })
}

pub fn extract(cmd: ExtractCommand) -> Result<()> {
    match cmd {
        ExtractCommand::Backfill {
            data,
            range,
            source,
            width,
        } => {
            let store = data.store(width)?;
            let range = range.range()?;
            multi_thread()?.block_on(async {
                let src = connect_source(data.chain_id, &source).await?;
                eprintln!("source {} ({} traces)", src.name(), if src.coverage().traces { "with" } else { "without" });
                let report = paralens_extract::backfill::backfill(src.as_ref(), &store, range, source.concurrency, None).await?;
                if let Some(end) = report.clamped_to {
                    eprintln!("clamped to the finalized head: end {end}");
                }
                println!(
                    "{}",
                    serde_json::json!({
                        "written": report.written.iter().map(ToString::to_string).collect::<Vec<_>>(),
                        "skipped": report.skipped.len(),
                        "clamped_to": report.clamped_to,
                    })
                );
                Ok(())
            })
        }
        ExtractCommand::Follow {
            data,
            source,
            width,
            interval_secs,
            metrics_addr,
            stop_after_secs,
        } => {
            let store = data.store(width)?;
            multi_thread()?.block_on(async {
                let src = connect_source(data.chain_id, &source).await?;
                let metrics = Registry::new();
                if let Some(addr) = metrics_addr {
                    let m = metrics.clone();
                    tokio::spawn(async move {
                        if let Err(e) = paralens_telemetry::serve(addr, m).await {
                            tracing::error!(error = %e, "metrics server stopped");
                        }
                    });
                }
                let follower = paralens_extract::follow::Follower::new(
                    src.as_ref(),
                    &store,
                    metrics,
                    paralens_extract::follow::FollowConfig::default(),
                );
                let stop = async move {
                    if stop_after_secs > 0 {
                        tokio::time::sleep(Duration::from_secs(stop_after_secs)).await;
                    } else {
                        let _ = tokio::signal::ctrl_c().await;
                    }
                };
                follower
                    .run(Duration::from_secs(interval_secs), stop)
                    .await?;
                Ok(())
            })
        }
        ExtractCommand::ImportCryo { data, dir, width } => {
            let store = data.store(width)?;
            let import = paralens_extract::cryo::read_dir(&dir)?;
            let Some(range) = import.batch.range else {
                bail!("no blocks found under {}", dir.display());
            };
            let parts = store.layout().whole_partitions(range);
            if parts.is_empty() {
                bail!(
                    "{range} holds no whole partition of width {}",
                    store.layout().partition_width
                );
            }
            for p in &parts {
                let out = store.write_batch(&import.batch.slice(*p), "cryo")?;
                println!("{p}: {} tables", out.len());
            }
            eprintln!(
                "{} files; {} partitions; blocks outside whole partitions were not written",
                import.files,
                parts.len()
            );
            Ok(())
        }
        ExtractCommand::BigquerySchema { project, dataset } => {
            let token = std::env::var("BIGQUERY_ACCESS_TOKEN")
                .context("BIGQUERY_ACCESS_TOKEN is not set (gcloud auth print-access-token)")?;
            let bq = paralens_extract::bigquery::BigQuery::new(project, token, 1 << 30);
            multi_thread()?.block_on(async {
                let tables: Vec<&str> = paralens_extract::bigquery::REQUIRED_COLUMNS
                    .iter()
                    .map(|(t, _)| *t)
                    .collect();
                let found = bq.columns(&dataset, &tables).await?;
                let missing = paralens_extract::bigquery::missing_columns(&found);
                if missing.is_empty() {
                    println!("{dataset}: every required column is present");
                    Ok(())
                } else {
                    bail!("{dataset} lacks: {}", missing.join(", "))
                }
            })
        }
        ExtractCommand::Verify { data } => {
            let store = data.store(None)?;
            let parts = store.partitions(Table::Blocks)?;
            let breaks = store.chain_breaks()?;
            for (a, b) in &breaks {
                println!("break between {a} and {b}");
            }
            println!("{} block partitions, {} breaks", parts.len(), breaks.len());
            if breaks.is_empty() {
                Ok(())
            } else {
                bail!("the stored chain has breaks")
            }
        }
    }
}

fn partitions(store: &FactStore, range: BlockRange) -> Result<Vec<BlockRange>> {
    let held: std::collections::BTreeSet<BlockRange> =
        store.partitions(Table::Blocks)?.into_iter().collect();
    let parts: Vec<BlockRange> = store
        .layout()
        .whole_partitions(range)
        .into_iter()
        .filter(|p| held.contains(p))
        .collect();
    if parts.is_empty() {
        bail!("no stored whole partitions in {range}; run `paralens extract backfill` first");
    }
    Ok(parts)
}

pub fn decode(data: &DataArgs, range: &RangeArgs) -> Result<()> {
    let store = data.store(None)?;
    for p in partitions(&store, range.range()?)? {
        let (decoded, _) = paralens_decode::decode_partition(&store, &data.data_dir, p)?;
        println!(
            "{p}: {} transfers, {} approvals, {} upgrades, {} skipped",
            decoded.transfers.len(),
            decoded.approvals.len(),
            decoded.upgrades.len(),
            decoded.skipped.values().sum::<u64>()
        );
    }
    Ok(())
}

pub fn features(cmd: FeaturesCommand) -> Result<()> {
    let FeaturesCommand::Build { data, range } = cmd;
    let store = data.store(None)?;
    for p in partitions(&store, range.range()?)? {
        let (f, _) = paralens_features::build_partition(&store, &data.data_dir, p)?;
        println!(
            "{p}: {} contracts, {} addresses, {} approved pulls",
            f.contracts.len(),
            f.addresses.len(),
            f.pulls.len()
        );
    }
    Ok(())
}

/// No RPC configured: a job that needs code fails instead of reading empty
/// code, which would silently change its output.
struct NoCode(u64);

#[async_trait::async_trait]
impl paralens_jobs::CodeSource for NoCode {
    async fn code_at(&self, _address: Address, _block: u64) -> Result<Bytes, String> {
        Err(format!(
            "this job reads contract code; set the RPC URL for chain {} (ETH_RPC_URL or BASE_RPC_URL)",
            self.0
        ))
    }
}

/// Code at finalized blocks from a chain-checked RPC.
struct RpcCode(JsonRpc);

#[async_trait::async_trait]
impl paralens_jobs::CodeSource for RpcCode {
    async fn code_at(&self, address: Address, block: u64) -> Result<Bytes, String> {
        self.0
            .code_at(address, block)
            .await
            .map_err(|e| e.to_string())
    }
}

pub fn jobs(cmd: JobsCommand) -> Result<()> {
    match cmd {
        JobsCommand::List => {
            for j in paralens_jobs::all_jobs() {
                println!("{} {}", j.name(), j.version());
            }
            Ok(())
        }
        JobsCommand::Run {
            job,
            data,
            range,
            rpc_url: url,
        } => {
            let job = paralens_jobs::job_by_name(&job)
                .with_context(|| format!("unknown job {job:?}; see `paralens jobs list`"))?;
            let store = data.store(None)?;
            let parts = partitions(&store, range.range()?)?;
            multi_thread()?.block_on(async {
                let code: Box<dyn paralens_jobs::CodeSource> =
                    match rpc_url(data.chain_id, url.as_ref()) {
                        Ok(url) => {
                            let rpc = JsonRpc::new(url);
                            let reported = rpc.chain_id().await?;
                            if reported != data.chain_id {
                                bail!("RPC reports chain {reported}, expected {}", data.chain_id);
                            }
                            Box::new(RpcCode(rpc))
                        }
                        Err(_) => Box::new(NoCode(data.chain_id)),
                    };
                for p in parts {
                    let out = paralens_jobs::run_partition(
                        job.as_ref(),
                        &store,
                        &data.data_dir,
                        p,
                        code.as_ref(),
                    )
                    .await?;
                    println!("{p}: {out:?}");
                }
                Ok(())
            })
        }
    }
}

fn load_index(root: &Path, serving: &Path, chains: &[u64]) -> Result<paralens_jobs::FindingsIndex> {
    let serving = paralens_jobs::Serving::load(serving)?;
    Ok(paralens_jobs::FindingsIndex::load(root, &serving, chains)?)
}

pub fn feed(cmd: FeedCommand) -> Result<()> {
    let FeedCommand::Build {
        data,
        date,
        serving,
    } = cmd;
    let store = data.store(None)?;
    let index = load_index(&data.data_dir, &serving, &[data.chain_id])?;
    let day = paralens_feed::Day::parse(&date)?;
    let feed = paralens_feed::build(&store, &index, day)?;
    let id = paralens_feed::write(&data.data_dir, &feed)?;
    println!(
        "{}: blocks {}..{}, {} deployments in {} groups ({id})",
        feed.date,
        feed.start_block,
        feed.end_block,
        feed.deployments,
        feed.groups.len()
    );
    Ok(())
}

pub fn warehouse(cmd: WarehouseCommand) -> Result<()> {
    match cmd {
        WarehouseCommand::Ddl { chain_id, database } => {
            for stmt in paralens_warehouse::ddl(&database, chain_id) {
                println!("{stmt};\n");
            }
            Ok(())
        }
        WarehouseCommand::Load {
            data,
            clickhouse,
            serving,
        } => {
            let store = data.store(None)?;
            let ch = paralens_warehouse::ClickHouse::new(
                &clickhouse.url,
                &clickhouse.database,
                clickhouse.user,
                clickhouse.password,
            );
            multi_thread()?.block_on(async {
                ch.migrate(data.chain_id).await?;
                let (mut loaded, mut present) = (0, 0);
                for t in paralens_warehouse::tables() {
                    let ds = match t.dataset {
                        "facts" => store.dataset().clone(),
                        "decoded" => paralens_decode::dataset(&data.data_dir, data.chain_id),
                        _ => paralens_features::dataset(&data.data_dir, data.chain_id),
                    };
                    for p in ds.list(t.name)? {
                        let Some(m) = ds.manifest(t.name, p)? else { continue };
                        let bytes = std::fs::read(ds.parquet_path(t.name, p))?;
                        if ch.load_partition(&t, &m, bytes).await? {
                            loaded += 1;
                        } else {
                            present += 1;
                        }
                    }
                }
                let serving = paralens_jobs::Serving::load(&serving)?;
                let findings_store = paralens_jobs::FindingsStore::new(&data.data_dir);
                let mut findings = 0;
                for s in &serving.jobs {
                    let all = findings_store.read_all(&s.job, &s.version, data.chain_id)?;
                    findings += ch.load_findings(&all).await?;
                }
                println!("{loaded} partitions loaded, {present} already present, {findings} findings upserted");
                Ok(())
            })
        }
    }
}

const NAME: &str = "0x06fdde03";
const VERSION: &str = "0x54fd4d50";

fn abi_string(hex: &str) -> Option<String> {
    let bytes = alloy_primitives::hex::decode(hex.trim_start_matches("0x")).ok()?;
    let len = usize::try_from(alloy_primitives::U256::from_be_slice(bytes.get(32..64)?)).ok()?;
    String::from_utf8(bytes.get(64..64 + len)?.to_vec()).ok()
}

async fn token_domain(rpc: &JsonRpc, asset: Address) -> Result<(String, String)> {
    let mut out = Vec::new();
    for sel in [NAME, VERSION] {
        let raw: String = rpc
            .call(
                "eth_call",
                serde_json::json!([{"to": asset, "data": sel}, "finalized"]),
            )
            .await?;
        out.push(abi_string(&raw).context("the asset's name()/version() is not an ABI string")?);
    }
    Ok((out.remove(0), out.remove(0)))
}

/// Read an asset's EIP-712 domain on `chain`, checking the endpoint's chain id.
async fn asset_domain(chain: u64, asset: Address) -> Result<(String, String)> {
    let url = match rpc_url(chain, None) {
        Ok(u) => u,
        // Base Sepolia has a public endpoint; it carries no key.
        Err(_) if chain == 84532 => "https://sepolia.base.org".to_string(),
        Err(e) => return Err(e),
    };
    let rpc = JsonRpc::new(url);
    let reported = rpc.chain_id().await?;
    if reported != chain {
        bail!("RPC for x402 reports chain {reported}, expected {chain}");
    }
    token_domain(&rpc, asset).await
}

/// Coinbase's hosted facilitator (Base mainnet among others).
const CDP_FACILITATOR: &str = "https://api.cdp.coinbase.com/platform/v2/x402";
/// PayAI's facilitator: no account for the first 1,000 settlements.
const PAYAI_FACILITATOR: &str = "https://facilitator.payai.network";

/// x402 settings from the environment. `None` when PARALENS_X402_PAY_TO is unset.
///
/// - `PARALENS_X402_PAY_TO`: the address that receives USDC (no key is ever held here)
/// - `PARALENS_X402_NETWORKS`: comma-separated CAIP-2 ids (default `eip155:8453`)
/// - `PAYAI_API_KEY_ID`, `PAYAI_API_KEY_SECRET`: a PayAI key (optional; the
///   facilitator is free for the first 1,000 settlements without one)
/// - `CDP_API_KEY_ID`, `CDP_API_KEY_SECRET`: a Coinbase CDP Ed25519 key
/// - `PARALENS_X402_FACILITATOR_URL`: defaults to PayAI, or to CDP with CDP keys;
///   `PARALENS_X402_FACILITATOR_AUTH`: a fixed `Authorization` value for another
/// - `PARALENS_PUBLIC_URL`: e.g. `https://api.paralens.ai`
async fn x402_from_env(
) -> Result<Option<(paralens_api::X402Config, Arc<paralens_api::HttpFacilitator>)>> {
    use paralens_api::x402::{BASE_MAINNET, BASE_SEPOLIA};
    use paralens_api::PaymentOption;
    let Ok(pay_to) = std::env::var("PARALENS_X402_PAY_TO") else {
        return Ok(None);
    };
    let pay_to: Address = pay_to
        .parse()
        .context("PARALENS_X402_PAY_TO is not an address")?;
    let public = std::env::var("PARALENS_PUBLIC_URL")
        .context("PARALENS_PUBLIC_URL is required with x402")?;
    let nonempty = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let cdp = match (nonempty("CDP_API_KEY_ID"), nonempty("CDP_API_KEY_SECRET")) {
        (Some(id), Some(secret)) => Some(
            paralens_api::CdpKey::new(&id, &secret)
                .map_err(|e| anyhow::anyhow!("CDP API key: {e}"))?,
        ),
        (None, None) => None,
        _ => bail!("set both CDP_API_KEY_ID and CDP_API_KEY_SECRET, or neither"),
    };
    let payai = match (
        nonempty("PAYAI_API_KEY_ID"),
        nonempty("PAYAI_API_KEY_SECRET"),
    ) {
        (Some(id), Some(secret)) => Some(
            paralens_api::PayAiKey::new(&id, &secret)
                .map_err(|e| anyhow::anyhow!("PayAI API key: {e}"))?,
        ),
        (None, None) => None,
        _ => bail!("set both PAYAI_API_KEY_ID and PAYAI_API_KEY_SECRET, or neither"),
    };
    if cdp.is_some() && payai.is_some() {
        bail!("set CDP or PayAI keys, not both");
    }
    let facilitator = match (nonempty("PARALENS_X402_FACILITATOR_URL"), &cdp, &payai) {
        (Some(url), _, _) => url,
        (None, Some(_), _) => CDP_FACILITATOR.to_string(),
        (None, None, Some(_)) => PAYAI_FACILITATOR.to_string(),
        (None, None, None) => PAYAI_FACILITATOR.to_string(),
    };
    let auth = match (cdp, payai, nonempty("PARALENS_X402_FACILITATOR_AUTH")) {
        (Some(key), None, None) => paralens_api::FacilitatorAuth::Cdp(key),
        (None, Some(key), None) => paralens_api::FacilitatorAuth::PayAi(key),
        (None, None, Some(v)) => paralens_api::FacilitatorAuth::Static(v),
        (None, None, None) => paralens_api::FacilitatorAuth::None,
        _ => bail!("facilitator keys and PARALENS_X402_FACILITATOR_AUTH are exclusive"),
    };
    let networks = std::env::var("PARALENS_X402_NETWORKS")
        .or_else(|_| std::env::var("PARALENS_X402_NETWORK"))
        .unwrap_or_else(|_| BASE_MAINNET.into());
    let mut options = Vec::new();
    for network in networks.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        // The EIP-712 domain the client signs over must be the token's own.
        let option = match network {
            BASE_MAINNET => {
                let mut o = PaymentOption::base_mainnet();
                match asset_domain(8453, o.asset).await {
                    Ok((name, version)) => {
                        if name != o.domain_name || version != o.domain_version {
                            bail!(
                                "Base USDC reports domain ({name}, {version}), expected ({}, {})",
                                o.domain_name,
                                o.domain_version
                            );
                        }
                        (o.domain_name, o.domain_version) = (name, version);
                    }
                    Err(_) => tracing::warn!(
                        "no Base RPC: advertising the USDC domain verified in research-notes.md"
                    ),
                }
                o
            }
            BASE_SEPOLIA => {
                let probe = PaymentOption::base_sepolia("", "");
                let (name, version) = asset_domain(84532, probe.asset)
                    .await
                    .context("the testnet USDC domain must be read on chain before serving")?;
                PaymentOption::base_sepolia(&name, &version)
            }
            other => bail!(
                "PARALENS_X402_NETWORKS: {other} is not supported ({BASE_MAINNET}, {BASE_SEPOLIA})"
            ),
        };
        options.push(option);
    }
    if options.is_empty() {
        bail!("PARALENS_X402_NETWORKS names no network");
    }
    Ok(Some((
        paralens_api::X402Config::new(options, pay_to, &public),
        Arc::new(paralens_api::HttpFacilitator::new(&facilitator, auth)),
    )))
}

pub fn x402(cmd: X402Command) -> Result<()> {
    if let X402Command::Report { ledger } = cmd {
        return x402_report(&ledger);
    }
    multi_thread()?.block_on(async {
        let (cfg, facilitator) = x402_from_env()
            .await?
            .context("PARALENS_X402_PAY_TO is not set")?;
        let supported = facilitator.supported().await.map_err(anyhow::Error::msg)?;
        let kinds = supported
            .get("kinds")
            .and_then(|k| k.as_array())
            .cloned()
            .unwrap_or_default();
        let mut missing = Vec::new();
        for o in &cfg.options {
            println!(
                "asset {} domain ({}, {}) on {}",
                o.asset, o.domain_name, o.domain_version, o.network
            );
            let ok = kinds.iter().any(|k| {
                k.get("scheme").and_then(|s| s.as_str()) == Some("exact")
                    && k.get("network").and_then(|n| n.as_str()) == Some(o.network.as_str())
                    && k.get("x402Version")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(2)
                        == 2
            });
            if ok {
                println!("facilitator supports exact on {}", o.network);
            } else {
                missing.push(o.network.clone());
            }
        }
        if missing.is_empty() {
            Ok(())
        } else {
            bail!(
                "the facilitator does not list x402 v2 exact on {}",
                missing.join(", ")
            )
        }
    })
}

/// Revenue and outcomes from the payment ledger.
fn x402_report(ledger: &Path) -> Result<()> {
    use std::collections::BTreeMap;
    let text =
        std::fs::read_to_string(ledger).with_context(|| format!("reading {}", ledger.display()))?;
    let mut outcomes: BTreeMap<String, u64> = BTreeMap::new();
    let mut revenue: BTreeMap<(String, String), (u64, u128)> = BTreeMap::new();
    let mut payers: BTreeMap<String, (u64, u128)> = BTreeMap::new();
    for line in text.lines() {
        let Ok(e) = serde_json::from_str::<paralens_api::x402::LedgerEntry>(line) else {
            continue;
        };
        *outcomes.entry(e.outcome.clone()).or_default() += 1;
        if e.outcome == "settled" {
            let amount: u128 = e.amount_atomic.parse().unwrap_or(0);
            let r = revenue
                .entry((e.product.clone(), e.network.clone()))
                .or_default();
            r.0 += 1;
            r.1 += amount;
            let p = payers
                .entry(e.payer.clone().unwrap_or_default())
                .or_default();
            p.0 += 1;
            p.1 += amount;
        }
    }
    let usd = |atomic: u128| format!("{:.6}", atomic as f64 / 1e6);
    println!("outcomes");
    for (k, v) in &outcomes {
        println!("  {k:<16} {v}");
    }
    println!("revenue (settled)");
    let (mut n, mut total) = (0u64, 0u128);
    for ((product, network), (count, amount)) in &revenue {
        println!(
            "  {product:<26} {network:<14} {count:>6} payments  ${}",
            usd(*amount)
        );
        n += count;
        total += amount;
    }
    if n > 0 {
        println!(
            "  total {n} payments, ${}, average ${}",
            usd(total),
            usd(total / u128::from(n))
        );
    }
    println!("payers: {}", payers.len());
    let mut top: Vec<_> = payers.into_iter().collect();
    top.sort_by_key(|a| std::cmp::Reverse(a.1 .1));
    for (payer, (count, amount)) in top.into_iter().take(10) {
        println!("  {payer} {count:>6} payments  ${}", usd(amount));
    }
    Ok(())
}

/// Transaction analysis per chain. Traces come from `TRACE_RPC_URL` (1) /
/// `TRACE_RPC_URL_BASE` (8453) when set, else from HyperSync with
/// `ENVIO_API_TOKEN`. Every source is checked to report its chain id (I10): one
/// that reports another chain stops the server, one that does not answer (an
/// outage, an expired token) only leaves its chain without transaction analysis.
async fn tx_analyzers() -> Result<Vec<(u64, Arc<dyn paralens_api::TxAnalyzer>)>> {
    use crate::txn::{EngineTx, TraceSource};
    let registry = crate::txn::registry()?;
    let mut out: Vec<(u64, Arc<dyn paralens_api::TxAnalyzer>)> = Vec::new();
    for (chain, var, hypersync) in [
        (1u64, "TRACE_RPC_URL", "https://eth-traces.hypersync.xyz"),
        (
            8453u64,
            "TRACE_RPC_URL_BASE",
            "https://base-traces.hypersync.xyz",
        ),
    ] {
        let source = if let Some(url) = std::env::var(var).ok().filter(|u| !u.trim().is_empty()) {
            let client = JsonRpc::new(url.clone());
            let Some(reported) = answered(chain, var, client.chain_id()).await else {
                continue;
            };
            if reported != chain {
                bail!("{var} reports chain {reported}, expected {chain}");
            }
            TraceSource::Geth(url)
        } else if let (Ok(token), Ok(rpc)) =
            (std::env::var("ENVIO_API_TOKEN"), rpc_url(chain, None))
        {
            let probe = paralens_txn::reconstruction::ingestion::HyperSyncProvider::new(
                paralens_txn::ChainId::from_u64(chain),
                hypersync,
                token.clone(),
            )?;
            let Some(reported) = answered(chain, "HyperSync", probe.endpoint_chain_id()).await
            else {
                continue;
            };
            if reported != chain {
                bail!("HyperSync reports chain {reported}, expected {chain}");
            }
            let rpc = JsonRpc::new(rpc);
            if rpc.chain_id().await? != chain {
                bail!("the chain {chain} RPC reports another chain");
            }
            TraceSource::HyperSync {
                url: hypersync.to_string(),
                token,
                rpc,
            }
        } else {
            continue;
        };
        let price = if chain == 1 {
            rpc_url(1, None).ok()
        } else {
            None
        };
        out.push((
            chain,
            Arc::new(EngineTx::new(source, chain, registry.clone(), price)),
        ));
    }
    Ok(out)
}

/// How long a trace source has to report its chain id at startup.
const SOURCE_PROBE: std::time::Duration = std::time::Duration::from_secs(10);

/// The chain id a trace source reports, or `None` (logged, without the error
/// text, which can carry a URL) when it fails or stays silent.
async fn answered<E>(
    chain: u64,
    source: &str,
    probe: impl std::future::Future<Output = std::result::Result<u64, E>>,
) -> Option<u64> {
    let reported = tokio::time::timeout(SOURCE_PROBE, probe).await;
    if let Ok(Ok(id)) = reported {
        return Some(id);
    }
    tracing::error!(
        chain,
        source,
        "trace source did not answer; transaction analysis is off for this chain"
    );
    None
}

pub fn serve(args: ServeArgs) -> Result<()> {
    let index = load_index(&args.data_dir, &args.serving, &paralens_api::CHAINS)?;
    eprintln!("{} served findings", index.len());
    let eval = std::fs::read(&args.eval)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let mut state = paralens_api::AppState::new(args.data_dir.clone(), index, Registry::new());
    state.eval = eval;
    state.rate_limit_per_minute = args.rate_limit;
    state.trust_forwarded = args.trust_proxy;
    state.twins_dir.clone_from(&args.twins_dir);
    state.tx_slots = Arc::new(tokio::sync::Semaphore::new(args.tx_concurrency.max(1)));
    state.allowed_origins = args
        .allowed_origins
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    multi_thread()?.block_on(async move {
        for chain in paralens_api::CHAINS {
            if let Ok(url) = rpc_url(chain, None) {
                let live = paralens_api::RpcLive::connect(&url, chain)
                    .await
                    .map_err(anyhow::Error::msg)?;
                state.live.insert(chain, Arc::new(live));
                eprintln!("live code reads on chain {chain}");
            }
        }
        for (chain, analyzer) in tx_analyzers().await? {
            state.tx.insert(chain, analyzer);
            eprintln!("transaction analysis on chain {chain}");
        }
        if let Some((cfg, facilitator)) = x402_from_env().await? {
            for o in &cfg.options {
                eprintln!("x402: {} on {}", o.asset, o.network);
            }
            state.payments =
                paralens_api::Payments::open(args.data_dir.join("payments/ledger.jsonl"))?;
            state.x402 = Some(cfg);
            state.facilitator = Some(facilitator);
        } else if !args.allow_unpaid {
            bail!("x402 is not configured (PARALENS_X402_PAY_TO); pass --allow-unpaid to serve paid routes for free (development only)");
        } else {
            eprintln!("WARNING: x402 is off; paid routes are free");
        }
        let shutdown = async {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("SIGTERM handler");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {},
                _ = term.recv() => {},
            }
            tracing::info!("shutting down");
        };
        paralens_api::serve(args.addr, Arc::new(state), shutdown).await?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::answered;

    #[tokio::test(start_paused = true)]
    async fn a_dead_trace_source_never_blocks_startup() {
        assert_eq!(answered(1, "t", async { Ok::<_, ()>(1) }).await, Some(1));
        assert_eq!(answered(1, "t", async { Err::<u64, _>(()) }).await, None);
        let silent = std::future::pending::<Result<u64, ()>>();
        assert_eq!(answered(1, "t", silent).await, None);
        // Another chain's id comes back as is: the caller must refuse it.
        assert_eq!(answered(1, "t", async { Ok::<_, ()>(5) }).await, Some(5));
    }
}
