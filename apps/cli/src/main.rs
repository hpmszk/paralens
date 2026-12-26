//! `paralens`: the pipeline (extract → decode → features → jobs → feed →
//! warehouse), the server, contract inspection and the evaluation gate.

mod pipeline;
mod risk;
mod rpc;
mod store;
mod txn;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use alloy_primitives::Address;
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use paralens_classify::rules;
use paralens_eval::gate::{self, Baseline};
use paralens_findings::{Family, Subject};

#[derive(Parser)]
#[command(
    name = "paralens",
    version,
    about = "Contract intelligence with evidence"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Analyze a contract and print the analysis and any finding as JSON.
    Inspect {
        /// A contract address (read over RPC), `@path` to a hex file, or raw hex.
        target: String,
        #[command(flatten)]
        chain: ChainArgs,
    },
    /// Save a contract's runtime code into the evaluation set, pinned to a block.
    FetchCode {
        address: Address,
        #[command(flatten)]
        chain: ChainArgs,
        #[arg(long, default_value = "eval/bytecode")]
        out_dir: PathBuf,
    },
    /// The evaluation gate.
    Eval {
        #[command(subcommand)]
        command: EvalCommand,
    },
    /// Fill and follow the immutable fact store.
    Extract {
        #[command(subcommand)]
        command: pipeline::ExtractCommand,
    },
    /// Decode token transfers, approvals and proxy upgrades from stored logs.
    Decode {
        #[command(flatten)]
        data: pipeline::DataArgs,
        #[command(flatten)]
        range: pipeline::RangeArgs,
    },
    /// Feature tables.
    Features {
        #[command(subcommand)]
        command: pipeline::FeaturesCommand,
    },
    /// Versioned jobs and the findings store.
    Jobs {
        #[command(subcommand)]
        command: pipeline::JobsCommand,
    },
    /// The daily family feed.
    Feed {
        #[command(subcommand)]
        command: pipeline::FeedCommand,
    },
    /// ClickHouse.
    Warehouse {
        #[command(subcommand)]
        command: pipeline::WarehouseCommand,
    },
    /// Serve REST, MCP and (when configured) x402.
    Serve(pipeline::ServeArgs),
    /// Re-derive liquidation risk on Hyperliquid and compare it with the venue.
    Risk {
        #[command(subcommand)]
        command: risk::RiskCommand,
    },
    /// x402 configuration checks.
    X402 {
        #[command(subcommand)]
        command: pipeline::X402Command,
    },
}

#[derive(clap::Args)]
struct ChainArgs {
    /// Chain id. The RPC endpoint must report the same id.
    #[arg(long, default_value_t = 1)]
    chain_id: u64,
    /// JSON-RPC endpoint. Defaults to ETH_RPC_URL (chain 1) or BASE_RPC_URL (chain 8453).
    #[arg(long, hide_env_values = true)]
    rpc_url: Option<String>,
}

#[derive(clap::Args)]
struct EvalPaths {
    #[arg(long, default_value = "eval/labels")]
    labels: PathBuf,
    #[arg(long, default_value = "eval/bytecode")]
    bytecode: PathBuf,
    #[arg(long, default_value = "eval/baseline.json")]
    baseline: PathBuf,
}

#[derive(Subcommand)]
enum EvalCommand {
    /// Classify every labelled contract and compare with the baseline. Exits
    /// non-zero if the gate fails.
    Run {
        #[command(flatten)]
        paths: EvalPaths,
        /// Also write the full report as JSON here.
        #[arg(long)]
        report: Option<PathBuf>,
        /// Append the Markdown summary here (CI passes $GITHUB_STEP_SUMMARY).
        #[arg(long, env = "GITHUB_STEP_SUMMARY", hide_env_values = true)]
        summary: Option<PathBuf>,
    },
    /// Record the current classifier's predictions as the new baseline.
    Bless {
        #[command(flatten)]
        paths: EvalPaths,
    },
}

fn main() -> ExitCode {
    let _ = dotenvy::dotenv();
    pipeline::init_tracing();
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Inspect { target, chain } => inspect(&target, &chain),
        Command::FetchCode {
            address,
            chain,
            out_dir,
        } => fetch_code(address, &chain, &out_dir),
        Command::Eval {
            command:
                EvalCommand::Run {
                    paths,
                    report,
                    summary,
                },
        } => eval_run(&paths, report.as_deref(), summary.as_deref()),
        Command::Eval {
            command: EvalCommand::Bless { paths },
        } => eval_bless(&paths),
        Command::Extract { command } => pipeline::extract(command).map(|()| ExitCode::SUCCESS),
        Command::Decode { data, range } => {
            pipeline::decode(&data, &range).map(|()| ExitCode::SUCCESS)
        }
        Command::Features { command } => pipeline::features(command).map(|()| ExitCode::SUCCESS),
        Command::Jobs { command } => pipeline::jobs(command).map(|()| ExitCode::SUCCESS),
        Command::Feed { command } => pipeline::feed(command).map(|()| ExitCode::SUCCESS),
        Command::Warehouse { command } => pipeline::warehouse(command).map(|()| ExitCode::SUCCESS),
        Command::Serve(args) => pipeline::serve(args).map(|()| ExitCode::SUCCESS),
        Command::Risk { command } => risk::run(command).map(|()| ExitCode::SUCCESS),
        Command::X402 { command } => pipeline::x402(command).map(|()| ExitCode::SUCCESS),
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting the async runtime")
}

fn client(chain: &ChainArgs) -> Result<rpc::Client> {
    let url = match &chain.rpc_url {
        Some(url) => url.clone(),
        None => {
            let var = match chain.chain_id {
                1 => "ETH_RPC_URL",
                8453 => "BASE_RPC_URL",
                other => bail!("chain {other}: pass --rpc-url"),
            };
            std::env::var(var).with_context(|| format!("{var} is not set; pass --rpc-url"))?
        }
    };
    Ok(rpc::Client::new(url))
}

/// Read code at the latest block from an endpoint verified to serve `chain_id`.
fn read_code(address: Address, chain: &ChainArgs) -> Result<store::StoredCode> {
    let client = client(chain)?;
    runtime()?.block_on(async {
        client.expect_chain(chain.chain_id).await?;
        let block = client.block_number().await?;
        let code = client.code_at(address, block).await?;
        Ok(store::StoredCode::new(
            chain.chain_id,
            address,
            block,
            &code,
        ))
    })
}

fn inspect(target: &str, chain: &ChainArgs) -> Result<ExitCode> {
    let (subject, code, block) = if let Ok(address) = target.parse::<Address>() {
        let stored = read_code(address, chain)?;
        let code = stored.code()?;
        (
            Some(Subject {
                chain_id: chain.chain_id,
                address,
            }),
            code,
            Some(stored.block),
        )
    } else if let Some(path) = target.strip_prefix('@') {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        (None, paralens_bytecode::parse_hex(&text)?, None)
    } else {
        (None, paralens_bytecode::parse_hex(target)?, None)
    };
    let finding = match (subject, block) {
        (Some(subject), Some(block)) => rules::classify(subject, &code, block),
        _ => None,
    };
    let out = serde_json::json!({
        "subject": subject,
        "as_of_block": block,
        "analysis": paralens_bytecode::analyze(&code),
        "finding": finding,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(ExitCode::SUCCESS)
}

fn fetch_code(address: Address, chain: &ChainArgs, out_dir: &Path) -> Result<ExitCode> {
    let stored = read_code(address, chain)?;
    if stored.code()?.is_empty() {
        bail!(
            "{address} has no code on chain {} at block {}",
            chain.chain_id,
            stored.block
        );
    }
    let path = stored.write(out_dir)?;
    println!("wrote {} (block {})", path.display(), stored.block);
    Ok(ExitCode::SUCCESS)
}

/// Classify every labelled contract from the stored bytecode. Every label must
/// have stored code: the gate runs offline.
fn current_predictions(
    labels: &[paralens_eval::Label],
    bytecode_dir: &Path,
) -> Result<BTreeMap<Subject, Family>> {
    let mut predictions = BTreeMap::new();
    for label in labels {
        let subject = label.subject();
        let stored = store::StoredCode::read(bytecode_dir, subject).with_context(|| {
            format!(
                "label for chain {} {} has no stored code; run `paralens fetch-code {} --chain-id {}`",
                subject.chain_id, subject.address, subject.address, subject.chain_id
            )
        })?;
        if let Some(finding) = rules::classify(subject, &stored.code()?, stored.block) {
            predictions.insert(subject, finding.family());
        }
    }
    Ok(predictions)
}

fn eval_run(paths: &EvalPaths, report: Option<&Path>, summary: Option<&Path>) -> Result<ExitCode> {
    let labels = paralens_eval::labels::load_dir(&paths.labels)?;
    let predictions = current_predictions(&labels, &paths.bytecode)?;
    let baseline = store::read_baseline(&paths.baseline)?;
    let result = gate::check(&labels, rules::producer(), &predictions, &baseline);

    let markdown = result.markdown();
    println!("{markdown}");
    if let Some(path) = report {
        std::fs::write(path, serde_json::to_string_pretty(&result)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }
    if let Some(path) = summary {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("opening {}", path.display()))?;
        writeln!(file, "{markdown}")?;
    }
    Ok(if result.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn eval_bless(paths: &EvalPaths) -> Result<ExitCode> {
    let labels = paralens_eval::labels::load_dir(&paths.labels)?;
    let predictions = current_predictions(&labels, &paths.bytecode)?;
    let baseline = Baseline::from_predictions(rules::producer(), &labels, &predictions);
    store::write_baseline(&paths.baseline, &baseline)?;
    println!(
        "baseline is now {} {} ({} predictions on {} labels)",
        rules::JOB,
        rules::VERSION,
        baseline.predictions.len(),
        labels.len()
    );
    Ok(ExitCode::SUCCESS)
}
