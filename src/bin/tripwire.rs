//! Tripwire scan — run one transaction through the engine and the risk layer,
//! from the perspective of a watched wallet, and print the verdict + alerts.
//!
//! Two modes:
//!
//!   # Offline, against a committed corpus fixture (no RPC, no env):
//!   cargo run --bin tripwire -- --fixture tests/corpus/<cat>/<id> [--watched 0x..]
//!
//!   # Live, against a confirmed mainnet transaction (needs a trace RPC):
//!   cargo run --bin tripwire -- <tx_hash> [--watched 0x..]
//!
//! `--watched` overrides the assessed wallet; by default it is the transaction's
//! elected economic subject (falling back to the signer). This is the same
//! analysis→risk path Sentry runs on every confirmed transaction and Gatekeeper
//! runs on a simulated pending one.

use std::path::PathBuf;
use std::process;

use alloy_primitives::{Address, B256};
use anyhow::{bail, Context, Result};

use paralens::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{ChainId, ChainProvider, ChainnodesProvider};
use paralens::registry::{load_registry_from_slice, RegistryResolverImpl};
use paralens::tripwire::{assess, risk_input_from_analysis, NoOracle, TripwireReport, WatchConfig};
use paralens::FixtureProvider;

const ETHEREUM_REGISTRY_YAML: &str = include_str!("../registry/ethereum_v1.yaml");

#[derive(serde::Deserialize)]
struct FixtureSpec {
    tx_hash: String,
    #[serde(default = "default_chain")]
    chain: String,
}

fn default_chain() -> String {
    "ethereum".to_string()
}

struct Args {
    fixture: Option<PathBuf>,
    tx_hash: Option<String>,
    watched: Option<Address>,
}

fn parse_args() -> Result<Args> {
    let mut fixture = None;
    let mut tx_hash = None;
    let mut watched = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--fixture" => {
                fixture = Some(PathBuf::from(
                    it.next().context("--fixture needs a directory")?,
                ));
            }
            "--watched" => {
                let raw = it.next().context("--watched needs an address")?;
                watched = Some(raw.parse().with_context(|| format!("bad address {raw}"))?);
            }
            "-h" | "--help" => {
                print_help();
                process::exit(0);
            }
            other if other.starts_with("0x") && other.len() == 66 => {
                tx_hash = Some(other.to_string());
            }
            other => bail!("unexpected argument `{other}` (see --help)"),
        }
    }
    if fixture.is_none() && tx_hash.is_none() {
        print_help();
        bail!("provide either --fixture <dir> or a 0x tx hash");
    }
    Ok(Args {
        fixture,
        tx_hash,
        watched,
    })
}

fn print_help() {
    eprintln!(
        "tripwire — risk-assess one transaction for a watched wallet\n\n\
         Usage:\n  \
           tripwire --fixture <corpus-dir> [--watched 0x..]   (offline)\n  \
           tripwire <tx_hash> [--watched 0x..]                (live RPC)\n"
    );
}

fn chain_from_str(s: &str) -> ChainId {
    match s.trim().to_ascii_lowercase().as_str() {
        "base" | "8453" => ChainId::Base,
        "arbitrum" | "42161" => ChainId::Arbitrum,
        "optimism" | "10" => ChainId::Optimism,
        "polygon" | "137" => ChainId::Polygon,
        _ => ChainId::Ethereum,
    }
}

fn registry() -> Result<RegistryResolverImpl> {
    let snapshot = load_registry_from_slice(
        ETHEREUM_REGISTRY_YAML.as_bytes(),
        "embedded ethereum_v1.yaml",
    )?;
    Ok(RegistryResolverImpl::new(snapshot))
}

async fn analyze_fixture(dir: &PathBuf) -> Result<TransactionAnalysis> {
    let bytes = std::fs::read(dir.join("expected.json"))
        .with_context(|| format!("read {}/expected.json", dir.display()))?;
    let spec: FixtureSpec = serde_json::from_slice(&bytes).context("parse expected.json")?;
    let tx_hash: B256 = spec.tx_hash.parse().context("bad fixture tx_hash")?;
    let chain = chain_from_str(&spec.chain);
    let provider = FixtureProvider::new(dir.clone(), chain);
    let registry = registry()?;
    analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id: chain,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .context("fixture analysis")
}

async fn analyze_live(tx_hash: &str) -> Result<TransactionAnalysis> {
    let tx_hash: B256 = tx_hash.parse().context("bad tx hash")?;
    let chain = ChainId::Ethereum;
    let trace_url = trace_rpc_url_from_env()
        .context("trace RPC URL required (QUICKNODE_RPC_URL / TRACE_RPC_URL / CHAINNODES_API_KEY)")?;
    let valuation_url = std::env::var("ETH_RPC_URL").unwrap_or_else(|_| trace_url.clone());
    let provider = ChainnodesProvider::new(&trace_url, chain).context("provider init")?;
    let balance_diff = provider.fetch_prestate_diff(tx_hash).await.unwrap_or(None);
    let registry = registry()?;
    analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id: chain,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: Some(valuation_url.as_str()),
            balance_diff,
            on_stage: None,
        },
    )
    .await
    .context("live analysis")
}

fn print_human(report: &TripwireReport) {
    let banner = match report.verdict.as_str() {
        "block" => "⛔ BLOCK",
        "caution" => "⚠️  CAUTION",
        _ => "✅ SIGN",
    };
    println!("\n{banner}  —  {}", report.feed.headline);
    println!("  watched:  {}", report.feed.watched);
    println!("  intent:   {}", report.feed.intent_kind);
    if let Some(net) = &report.feed.net_usd {
        println!("  net:      {net}");
    }
    for note in &report.feed.notes {
        println!("  note:     {note}");
    }
    if report.alerts.is_empty() {
        println!("  alerts:   none");
    } else {
        println!("  alerts:");
        for a in &report.alerts {
            println!("    [{}] {} — {}", a.severity.to_uppercase(), a.title, a.reason);
            for e in &a.evidence {
                println!("        · {e}");
            }
        }
    }
    println!();
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        process::exit(1);
    }
}

async fn run() -> Result<()> {
    let args = parse_args()?;
    let analysis = if let Some(dir) = &args.fixture {
        analyze_fixture(dir).await?
    } else {
        analyze_live(args.tx_hash.as_deref().unwrap()).await?
    };

    let watched = args
        .watched
        .or(analysis.economic.subject)
        .unwrap_or(analysis.evidence.tx.from);

    let input = risk_input_from_analysis(&analysis, watched, &NoOracle);
    let assessment = assess(&input, &WatchConfig::default());
    let report = TripwireReport::from_assessment(&assessment);

    print_human(&report);
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
