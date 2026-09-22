//! `incentives` — derive what an incentive campaign's spend actually bought.
//!
//! Merkl answers *who was rewarded, and for how much contribution*. This binary
//! answers what capital stood behind that contribution, and what the campaign
//! therefore cost per dollar of it.
//!
//! Subcommands:
//!   report   derive a campaign from the live Merkl API and chain state
//!   replay   re-seal a stored run and check its output hash still matches
//!   record   mint an offline test fixture from live data
//!
//! Usage:
//!   incentives report --campaign <id> [--chain 1] [--out DIR] [--top 25] [--samples 5]
//!   incentives replay --run <run_id> [--out DIR]
//!   incentives record --campaign <id> --dir <fixture dir> [--chain 1]
//!
//! Environment:
//!   ETH_RPC_URL                chain RPC for state reads (report/record)
//!   MERKL_API_KEY              optional; raises rate limits
//!   PARALENS_DATA_DIR          snapshot archive + run store root
//!   PARALENS_STORAGE_BACKEND   local | s3 | r2 | supabase
//!   DATABASE_URL               optional Postgres run store

use std::path::PathBuf;

use anyhow::Context;
use paralens_incentives::adapters::rpc::RpcClient;
use paralens_incentives::adapters::LiveChainAccess;
use paralens_incentives::merkl::archive::Archive;
use paralens_incentives::merkl::client::{HttpMerklClient, MerklClient};
use paralens_incentives::report::render::render;
use paralens_incentives::run::derive::{execute, ChainAccess, DeriveOptions};
use paralens_incentives::store::file::FileRunStore;
use paralens_incentives::store::pg::PgRunStore;
use paralens_incentives::store::RunStore;

const USAGE: &str = "usage:\n  \
    incentives report --campaign <id> [--chain 1] [--out DIR] [--top 25] [--samples 5]\n  \
    incentives replay --run <run_id> [--out DIR]\n  \
    incentives record --campaign <id> --dir <fixture dir> [--chain 1]";

#[derive(Debug)]
enum Command {
    Report,
    Replay,
    Record,
}

#[derive(Debug)]
struct Args {
    command: Command,
    campaign: Option<String>,
    run_id: Option<String>,
    chain: u64,
    out_dir: PathBuf,
    fixture_dir: Option<PathBuf>,
    top_recipients: usize,
    samples: usize,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut it = std::env::args().skip(1);
    let command = match it.next().as_deref() {
        Some("report") => Command::Report,
        Some("replay") => Command::Replay,
        Some("record") => Command::Record,
        Some("-h" | "--help") | None => {
            eprintln!("{USAGE}");
            std::process::exit(0);
        }
        Some(other) => anyhow::bail!("unknown subcommand: {other}"),
    };

    let mut campaign = None;
    let mut run_id = None;
    let mut chain = 1u64;
    let mut out_dir = PathBuf::from("tmp/incentives");
    let mut fixture_dir = None;
    let mut top_recipients = 25usize;
    let mut samples = 5usize;

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--campaign" => campaign = Some(it.next().context("--campaign needs a value")?),
            "--run" => run_id = Some(it.next().context("--run needs a value")?),
            "--chain" => chain = it.next().context("--chain needs a value")?.parse()?,
            "--out" => out_dir = PathBuf::from(it.next().context("--out needs a value")?),
            "--dir" => fixture_dir = Some(PathBuf::from(it.next().context("--dir needs a value")?)),
            "--top" => top_recipients = it.next().context("--top needs a value")?.parse()?,
            "--samples" => samples = it.next().context("--samples needs a value")?.parse()?,
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }

    match command {
        Command::Report | Command::Record => {
            anyhow::ensure!(campaign.is_some(), "--campaign is required");
        }
        Command::Replay => anyhow::ensure!(run_id.is_some(), "--run is required"),
    }
    if matches!(command, Command::Record) {
        anyhow::ensure!(fixture_dir.is_some(), "--dir is required for record");
    }

    Ok(Args {
        command,
        campaign,
        run_id,
        chain,
        out_dir,
        fixture_dir,
        top_recipients,
        samples,
    })
}

fn data_root() -> PathBuf {
    std::env::var("PARALENS_DATA_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| PathBuf::from(".paralens_data"), PathBuf::from)
}

async fn open_store(root: &PathBuf) -> anyhow::Result<Box<dyn RunStore>> {
    match PgRunStore::from_env().await? {
        Some(store) => {
            eprintln!("[store] postgres");
            Ok(Box::new(store))
        }
        None => {
            eprintln!("[store] files under {}", root.display());
            Ok(Box::new(
                FileRunStore::open(root).context("open run store")?,
            ))
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let args = parse_args()?;
    let root = data_root();
    std::fs::create_dir_all(&args.out_dir).context("create --out dir")?;

    match args.command {
        Command::Report => report(&args, &root).await,
        Command::Replay => replay(&args, &root).await,
        Command::Record => record(&args, &root).await,
    }
}

async fn report(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    let campaign = args.campaign.clone().expect("checked in parse_args");
    let archive = Archive::open(root).context("open snapshot archive")?;
    let merkl = HttpMerklClient::new(Some(archive));

    eprintln!("[merkl] fetching campaign {campaign}");

    // Chain access is optional: without an RPC the run still reports shares and
    // gross, and says plainly that leverage was not measured.
    let chain: Option<Box<dyn ChainAccess>> = match std::env::var("ETH_RPC_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
    {
        Some(url) => {
            eprintln!("[chain] reading state via ETH_RPC_URL");
            let rpc = RpcClient::new(url, args.chain);
            match LiveChainAccess::new(rpc, None, 1) {
                Ok(access) => Some(Box::new(access)),
                Err(error) => {
                    eprintln!("[chain] unavailable: {error}");
                    None
                }
            }
        }
        None => {
            eprintln!("[chain] ETH_RPC_URL unset — leverage will not be measured");
            None
        }
    };

    let options = DeriveOptions {
        campaign_id: campaign,
        top_recipients: args.top_recipients,
        samples: args.samples,
    };
    let report = execute(&merkl, chain.as_deref(), &options)
        .await
        .context("derive campaign")?;

    let store = open_store(root).await?;
    store
        .put_run(&report)
        .await
        .map_err(|error| anyhow::anyhow!("persist run: {error}"))?;

    let path = args
        .out_dir
        .join(format!("{}.json", report.run_id.replace(':', "_")));
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&report).context("serialize report")?,
    )
    .context("write report artifact")?;
    eprintln!("[out] {}", path.display());

    println!("{}", render(&report));
    Ok(())
}

async fn replay(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    let run_id = args.run_id.clone().expect("checked in parse_args");
    let store = open_store(root).await?;
    let report = store
        .load_run(&run_id)
        .await
        .map_err(|error| anyhow::anyhow!("load run: {error}"))?
        .with_context(|| format!("run {run_id} not found"))?;

    let intact = report.verify_hash().context("verify output hash")?;
    println!("{}", render(&report));
    anyhow::ensure!(
        intact,
        "output hash mismatch: the stored artifact does not hash to {}",
        report.output_hash
    );
    eprintln!("[replay] output hash verified: {}", report.output_hash);
    Ok(())
}

/// Mint an offline fixture from live data, mirroring `paralens --dump-fixture`.
async fn record(args: &Args, root: &PathBuf) -> anyhow::Result<()> {
    let campaign_id = args.campaign.clone().expect("checked in parse_args");
    let dir = args.fixture_dir.clone().expect("checked in parse_args");
    std::fs::create_dir_all(&dir).context("create fixture dir")?;

    let archive = Archive::open(root).context("open snapshot archive")?;
    let merkl = HttpMerklClient::new(Some(archive));

    eprintln!("[record] fetching {campaign_id}");
    let campaign = merkl.campaign_by_id(&campaign_id).await?.value;
    let opportunity = merkl.opportunity(&campaign.opportunity_id).await?.value;
    let siblings = merkl
        .campaigns_for_opportunity(&campaign.opportunity_id)
        .await?
        .value;
    let tvl = merkl.tvl_records(&campaign.opportunity_id).await?.value;
    let rewards = merkl
        .rewards(campaign.distribution_chain_id, &campaign.campaign_id)
        .await?
        .value;

    // Re-serialize through `Value` so the fixture is the typed projection this
    // crate actually consumes, not whatever extra fields the API returned.
    let fixture = serde_json::json!({
        "campaign": raw_campaign(&campaign_id, &siblings)?,
        "opportunity": serde_json::to_value(RawOpportunity::from(&opportunity))?,
        "siblings": siblings
            .iter()
            .filter(|row| !row.campaign_id.eq_ignore_ascii_case(&campaign_id))
            .map(RawCampaign::from)
            .collect::<Vec<_>>(),
        "tvl_records": tvl
            .iter()
            .map(|record| serde_json::json!({
                "timestamp": record.timestamp,
                "total": decimal_number(Some(record.total)),
                "avg": decimal_number(record.avg),
            }))
            .collect::<Vec<_>>(),
        "rewards": {
            "complete": rewards.complete,
            "rows": rewards.rows.iter().map(|row| serde_json::json!({
                "recipient": row.recipient,
                "amount": row.amount.to_string(),
                "claimed": row.claimed.to_string(),
                "pending": row.pending.to_string(),
                "reason": row.reason,
                "rewardTokenAddress": row.reward_token_address,
            })).collect::<Vec<_>>(),
        }
    });

    let path = dir.join("merkl.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&fixture)?).context("write merkl.json")?;
    eprintln!("[record] wrote {}", path.display());
    eprintln!(
        "[record] add state.json by hand (frozen eth_call reads) and expected.json, \
         then review before committing"
    );
    Ok(())
}

// --- fixture serialization helpers -----------------------------------------

/// Emit a decimal as a raw JSON *number* token, preserving every digit.
///
/// Going via `f64` here would spend the precision the model works to keep:
/// fixtures are parsed back through `RawValue`, so writing the exact text is
/// what makes a recorded fixture round-trip bit-for-bit.
fn decimal_number(
    value: Option<rust_decimal::Decimal>,
) -> Option<Box<serde_json::value::RawValue>> {
    let value = value?;
    serde_json::value::RawValue::from_string(value.normalize().to_string()).ok()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RawCampaign {
    campaign_id: String,
    compute_chain_id: u64,
    distribution_chain_id: u64,
    #[serde(rename = "type")]
    kind: String,
    opportunity_id: String,
    amount: String,
    start_timestamp: i64,
    end_timestamp: i64,
    daily_rewards: Option<Box<serde_json::value::RawValue>>,
    creator_address: Option<String>,
    reward_token: Option<serde_json::Value>,
    params: Option<serde_json::Value>,
}

impl From<&paralens_incentives::merkl::model::CampaignRow> for RawCampaign {
    fn from(row: &paralens_incentives::merkl::model::CampaignRow) -> Self {
        Self {
            campaign_id: row.campaign_id.clone(),
            compute_chain_id: row.compute_chain_id,
            distribution_chain_id: row.distribution_chain_id,
            kind: row.kind.clone(),
            opportunity_id: row.opportunity_id.clone(),
            amount: row.amount.to_string(),
            start_timestamp: row.start_timestamp,
            end_timestamp: row.end_timestamp,
            daily_rewards: decimal_number(row.daily_rewards),
            creator_address: row.creator_address.clone(),
            reward_token: row.reward_token.as_ref().map(|token| {
                serde_json::json!({
                    "address": token.address,
                    "symbol": token.symbol,
                    "decimals": token.decimals,
                    "price": decimal_number(token.price),
                })
            }),
            params: row
                .params
                .as_ref()
                .and_then(|raw| serde_json::from_str(raw.get()).ok()),
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RawOpportunity {
    id: String,
    chain_id: u64,
    #[serde(rename = "type")]
    kind: String,
    identifier: String,
    name: String,
    status: String,
    tvl: Option<Box<serde_json::value::RawValue>>,
    apr: Option<Box<serde_json::value::RawValue>>,
    native_apr: Option<Box<serde_json::value::RawValue>>,
    daily_rewards: Option<Box<serde_json::value::RawValue>>,
}

impl From<&paralens_incentives::merkl::model::OpportunityRow> for RawOpportunity {
    fn from(row: &paralens_incentives::merkl::model::OpportunityRow) -> Self {
        Self {
            id: row.id.clone(),
            chain_id: row.chain_id,
            kind: row.kind.clone(),
            identifier: row.identifier.clone(),
            name: row.name.clone(),
            status: row.status.clone(),
            tvl: decimal_number(row.tvl),
            apr: decimal_number(row.apr),
            native_apr: decimal_number(row.native_apr),
            daily_rewards: decimal_number(row.daily_rewards),
        }
    }
}

fn raw_campaign(
    campaign_id: &str,
    all: &[paralens_incentives::merkl::model::CampaignRow],
) -> anyhow::Result<serde_json::Value> {
    let row = all
        .iter()
        .find(|row| row.campaign_id.eq_ignore_ascii_case(campaign_id))
        .with_context(|| format!("campaign {campaign_id} absent from opportunity listing"))?;
    Ok(serde_json::to_value(RawCampaign::from(row))?)
}
