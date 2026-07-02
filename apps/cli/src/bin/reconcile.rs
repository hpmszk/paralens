//! Reconcile a wallet's computed balances against on-chain truth.
//!
//! Replays a set of the wallet's transactions through the engine + position
//! accounting, then checks each computed token balance against `balanceOf` /
//! `eth_getBalance` at a block via an archive node. Any drift is reported with a
//! classified cause — the prioritized backlog of edge cases the engine still
//! misses.
//!
//! Usage:
//!   # From a fetch_wallet report bundle (recommended):
//!   cargo run --bin reconcile -- \
//!     --wallet 0xWALLET \
//!     --from-report tmp/morpho-blue
//!
//!   # Manual tx list:
//!   cargo run --bin reconcile -- \
//!     --wallet 0xWALLET --block 21000000 \
//!     --truth-rpc $ARCHIVE_RPC_URL \
//!     0xTX1 0xTX2 0xTX3 ...
//!
//! Reads `.env` for `ETH_RPC_URL`, `TRACE_RPC_URL`, etc. (same as fetch_wallet).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process;

use alloy_primitives::{Address, B256};
use anyhow::{bail, Context, Result};

use paralens::analysis::{analyze_transaction, AnalyzeOptions};
use paralens::l2_ledger::tvfg::LaneId;
use paralens_wallet::position_accounting::ReplayRecord;
use paralens_wallet::reconciliation::{
    fifo_policy, lane_asset_map, load_wallet_report_csv, merge_lane_assets, reconcile,
    replay_computed_balances, resolve_wallet_report_path, DriftReport, RegistryTokenClass,
    RpcBalanceTruth,
};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{AssetId, ChainId, ChainnodesProvider};
use paralens::registry::{load_registry_from_slice, RegistryResolverImpl};

const ETHEREUM_REGISTRY_YAML: &str = paralens::registry::EMBEDDED_ETHEREUM_V1_YAML;

struct Args {
    wallet: Address,
    block: u64,
    trace_rpc: Option<String>,
    truth_rpc: String,
    txs: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "\
reconcile — replay wallet txs and compare computed balances to chain state

Usage:
  reconcile --wallet 0x.. --from-report <dir|wallet_report.csv>
  reconcile --wallet 0x.. --block N [--truth-rpc URL] [--trace-rpc URL] 0xTX...

Options:
  --wallet <addr>       Wallet to reconcile (required)
  --from-report <path>  fetch_wallet report dir or wallet_report.csv;
                        fills --block (max block in report) and tx hashes
  --block <n>           Block for on-chain balanceOf / eth_getBalance
                        (default: max block in --from-report)
  --truth-rpc <url>     Archive JSON-RPC (default: ETH_RPC_URL from .env)
  --trace-rpc <url>     debug_trace host (default: TRACE_RPC_URL / QUICKNODE_RPC_URL)

Env (via .env): ETH_RPC_URL, TRACE_RPC_URL, QUICKNODE_RPC_URL, CHAINNODES_API_KEY

CSV columns for manual shell extraction (first three fields are never quoted):
  block   = column 2:  cut -d, -f2
  tx_hash = column 3:  cut -d, -f3
"
    );
}

fn parse_args() -> Result<Args> {
    let mut wallet = None;
    let mut block = None;
    let mut trace_rpc = None;
    let mut truth_rpc = None;
    let mut from_report = None;
    let mut txs = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--wallet" => wallet = Some(it.next().context("--wallet needs an address")?),
            "--block" => {
                block = Some(
                    it.next()
                        .context("--block needs a number")?
                        .parse()
                        .context("invalid --block")?,
                )
            }
            "--from-report" => {
                from_report = Some(it.next().context("--from-report needs a path")?);
            }
            "--trace-rpc" => trace_rpc = Some(it.next().context("--trace-rpc needs a url")?),
            "--truth-rpc" => truth_rpc = Some(it.next().context("--truth-rpc needs a url")?),
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other if other.starts_with("0x") && other.len() == 66 => txs.push(other.to_string()),
            other => bail!("unexpected argument `{other}`"),
        }
    }

    if let Some(report_path) = from_report {
        let csv_path = resolve_wallet_report_path(PathBuf::from(&report_path).as_path());
        let (report_txs, report_block) = load_wallet_report_csv(&csv_path)?;
        eprintln!(
            "reconcile: loaded {} tx(s) from {} (max block {})",
            report_txs.len(),
            csv_path.display(),
            report_block
        );
        if txs.is_empty() {
            txs = report_txs;
        }
        if block.is_none() {
            block = Some(report_block);
        }
    }

    let wallet = wallet
        .context("--wallet is required")?
        .parse()
        .context("invalid --wallet address")?;
    let truth_rpc = truth_rpc
        .or_else(|| std::env::var("ETH_RPC_URL").ok())
        .context("--truth-rpc (archive node) is required; set ETH_RPC_URL in .env or pass --truth-rpc")?;
    let block = block.context("--block is required (or pass --from-report)")?;
    if txs.is_empty() {
        bail!("provide tx hashes on the command line or via --from-report <dir>");
    }
    Ok(Args {
        wallet,
        block,
        trace_rpc,
        truth_rpc,
        txs,
    })
}

fn registry() -> Result<RegistryResolverImpl> {
    Ok(RegistryResolverImpl::new(load_registry_from_slice(
        ETHEREUM_REGISTRY_YAML.as_bytes(),
        "embedded ethereum_v1.yaml",
    )?))
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        process::exit(1);
    }
}

async fn run() -> Result<()> {
    let args = parse_args()?;
    let chain = ChainId::Ethereum;
    let trace_url = match &args.trace_rpc {
        Some(u) => u.clone(),
        None => trace_rpc_url_from_env()
            .context("trace RPC required (--trace-rpc or QUICKNODE_RPC_URL/TRACE_RPC_URL)")?,
    };
    let provider = ChainnodesProvider::new(&trace_url, chain).context("provider init")?;
    let registry = registry()?;

    eprintln!(
        "reconcile: analyzing {} tx(s) for {:#x} at block {}",
        args.txs.len(),
        args.wallet,
        args.block
    );

    // Analyze each transaction → a replay record, accumulating the wallet-wide
    // LaneId → AssetId map needed to resolve token addresses for balanceOf.
    let mut records: Vec<ReplayRecord> = Vec::with_capacity(args.txs.len());
    let mut lane_assets: BTreeMap<LaneId, AssetId> = BTreeMap::new();
    for (i, raw) in args.txs.iter().enumerate() {
        let tx_hash: B256 = raw.parse().with_context(|| format!("bad tx hash {raw}"))?;
        eprintln!("reconcile: [{}/{}] analyze {raw}", i + 1, args.txs.len());
        let analysis = analyze_transaction(
            &provider,
            tx_hash,
            AnalyzeOptions {
                chain_id: chain,
                registry: &registry,
                classifier_version: 1,
                price_rpc_url: Some(args.truth_rpc.as_str()),
                balance_diff: None,
                on_stage: None,
            },
        )
        .await
        .with_context(|| format!("analyze {raw}"))?;
        merge_lane_assets(&mut lane_assets, lane_asset_map(chain.as_u64(), &analysis.evidence));
        records.push(ReplayRecord {
            chain_id: chain.as_u64(),
            block_number: analysis.reconstruction.block_number,
            block_hash: B256::ZERO,
            tx_index: 0,
            report_hash: format!("{tx_hash:#x}"),
            outcome: analysis.economic.clone(),
        });
    }
    // Replay strictly oldest-first.
    records.sort_by_key(|r| (r.block_number, r.tx_index));

    eprintln!("reconcile: replaying position accounting");
    let computed =
        replay_computed_balances(args.wallet, chain.as_u64(), records, &fifo_policy())?;

    // Count only the fungible lanes we can actually check.
    let checked = computed
        .keys()
        .filter(|l| {
            matches!(
                lane_assets.get(*l),
                Some(AssetId::NativeEth) | Some(AssetId::Erc20(_))
            )
        })
        .count();

    eprintln!("reconcile: checking {checked} asset(s) against chain state");
    let truth = RpcBalanceTruth::new(&args.truth_rpc);
    let classifier = RegistryTokenClass::new(&registry, chain.as_u64(), args.block);
    let drifts = reconcile(
        args.wallet,
        args.block,
        &computed,
        &lane_assets,
        &truth,
        &classifier,
        alloy_primitives::U256::ZERO,
    )
    .await?;

    let mut report = DriftReport::new();
    report.record(checked, drifts);

    if report.is_green() {
        println!(
            "✅ reconciled: {} asset(s) match chain state at block {}",
            report.checked, args.block
        );
    } else {
        println!(
            "⚠️  {} of {} asset(s) drift at block {} — backlog by cause: {:?}",
            report.drift_count, report.checked, args.block, report.by_cause
        );
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
