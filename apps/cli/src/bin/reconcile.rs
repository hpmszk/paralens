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
//!     --from-report tmp/my-wallet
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
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{AssetId, ChainId, ChainnodesProvider};
use paralens::registry::{load_registry_from_slice, RegistryResolverImpl};
use paralens_wallet::position_accounting::ReplayRecord;
use paralens_wallet::reconciliation::{
    fifo_policy, lane_asset_map, merge_lane_assets, reconcile, replay_computed_balances,
    resolve_wallet_report_path, DriftReport, RegistryTokenClass, RpcBalanceTruth,
};

const ETHEREUM_REGISTRY_YAML: &str = paralens::registry::EMBEDDED_ETHEREUM_V1_YAML;

struct Args {
    wallet: Address,
    block: u64,
    trace_rpc: Option<String>,
    truth_rpc: String,
    txs: Vec<String>,
    out: Option<PathBuf>,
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
  --out <path>          Write the DriftReport JSON to a file instead of only
                        printing it to stdout
  --max-txs <n>         Skip (exit non-zero) when the wallet has more txs — a
                        runtime guard; a partial replay would stamp a false
                        verdict, so oversize wallets stay unverified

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
    let mut out = None;
    let mut max_txs = None;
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
            "--out" => out = Some(PathBuf::from(it.next().context("--out needs a path")?)),
            "--max-txs" => {
                max_txs = Some(
                    it.next()
                        .context("--max-txs needs a number")?
                        .parse()
                        .context("invalid --max-txs")?,
                )
            }
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other if other.starts_with("0x") && other.len() == 66 => txs.push(other.to_string()),
            other => bail!("unexpected argument `{other}`"),
        }
    }

    let wallet: Address = wallet
        .context("--wallet is required")?
        .parse()
        .context("invalid --wallet address")?;

    if let Some(report_path) = from_report {
        let csv_path = resolve_wallet_report_path(PathBuf::from(&report_path).as_path());
        // A protocol-scoped report carries every user's txs — replay only the
        // rows this wallet signed, or the accounting mixes strangers' flows.
        let (report_txs, report_block) = load_wallet_report_csv_for_signer(&csv_path, wallet)?;
        eprintln!(
            "reconcile: loaded {} tx(s) signed by {wallet:#x} from {} (max block {report_block})",
            report_txs.len(),
            csv_path.display(),
        );
        if txs.is_empty() {
            txs = report_txs;
        }
        if block.is_none() {
            block = Some(report_block);
        }
    }
    if let Some(cap) = max_txs {
        if txs.len() > cap {
            // A truncated replay would misstate balances and stamp a false
            // verdict — skipping keeps the wallet honestly "unverified".
            bail!(
                "wallet has {} tx(s), above --max-txs {cap} — skipping rather than \
                 replaying a partial history",
                txs.len()
            );
        }
    }
    let truth_rpc = truth_rpc
        .or_else(|| std::env::var("ETH_RPC_URL").ok())
        .context(
            "--truth-rpc (archive node) is required; set ETH_RPC_URL in .env or pass --truth-rpc",
        )?;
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
        out,
    })
}

/// Read `(tx_hashes, max_block)` for one signer from a wallet report CSV.
///
/// Protocol-scoped reports (fetch_wallet pointed at a protocol contract) carry
/// every user's transactions; the generic loader would replay all of them.
/// Header-name indexed via the csv crate, so column position doesn't matter.
fn load_wallet_report_csv_for_signer(
    path: &std::path::Path,
    signer: Address,
) -> Result<(Vec<String>, u64)> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_path(path)
        .with_context(|| format!("open wallet report {}", path.display()))?;
    let headers = reader.headers().context("wallet report header")?;
    let col = |name: &str| headers.iter().position(|h| h == name);
    let (Some(block_i), Some(hash_i), Some(signer_i)) =
        (col("block"), col("tx_hash"), col("signer"))
    else {
        bail!("wallet report is missing block/tx_hash/signer columns");
    };

    let want = format!("{signer:#x}").to_ascii_lowercase();
    let mut hashes = Vec::new();
    let mut max_block = 0u64;
    for record in reader.records() {
        let record = record?;
        if record.get(signer_i).map(str::to_ascii_lowercase).as_deref() != Some(want.as_str()) {
            continue;
        }
        let (Some(block), Some(hash)) = (record.get(block_i), record.get(hash_i)) else {
            continue;
        };
        if !hash.starts_with("0x") || hash.len() != 66 {
            continue;
        }
        max_block = max_block.max(block.parse().unwrap_or(0));
        hashes.push(hash.to_string());
    }
    if hashes.is_empty() {
        bail!("no txs signed by {want} in {}", path.display());
    }
    Ok((hashes, max_block))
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
    // Cache-backed provider: replays hit the local .paralens_data store first,
    // so a wallet whose txs were already fetched/classified is CPU-bound.
    let store = paralens::DataStore::from_env(chain, &trace_url, "", false, false)
        .context("open paralens datastore")?;
    let provider = ChainnodesProvider::new_with_store(&trace_url, chain, Some(store))
        .context("provider init")?;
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
                price_snapshot: None,
                balance_diff: None,
                on_stage: None,
            },
        )
        .await
        .with_context(|| format!("analyze {raw}"))?;
        merge_lane_assets(
            &mut lane_assets,
            lane_asset_map(chain.as_u64(), &analysis.evidence),
        );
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
    let computed = replay_computed_balances(args.wallet, chain.as_u64(), records, &fifo_policy())?;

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
    let json = serde_json::to_string_pretty(&report)?;
    if let Some(path) = &args.out {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json.as_bytes())
            .with_context(|| format!("write {}", path.display()))?;
        eprintln!("reconcile: wrote verdict {}", path.display());
    }
    println!("{json}");
    Ok(())
}
