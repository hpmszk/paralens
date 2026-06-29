//! A/B differential: classify each transaction via the Geth provider
//! (`ChainnodesProvider`, the trusted baseline) and via the new
//! [`HyperSyncProvider`], then diff the classification.
//!
//! HyperSync serves flat Parity traces + an unanchored log list; the engine
//! rebuilds the nested call tree and re-attributes logs. This harness proves the
//! rebuilt path produces the same intents/motifs/movements as `callTracer +
//! withLog` before we trust HyperSync as the sole bulk-data source.
//!
//! Usage:
//!   cargo run --bin ab_validate -- <tx_hash> [<tx_hash> ...]
//!   cargo run --bin ab_validate -- --corpus           # all tests/corpus/** txs
//!
//! Env: ENVIO_API_TOKEN (+ optional HYPERSYNC_URL) for HyperSync; a Geth trace
//! URL (TRACE_RPC_URL / QUICKNODE_RPC_URL / CHAINNODES_API_KEY) for the baseline.

use std::path::Path;

use alloy_primitives::B256;
use anyhow::{Context, Result};
use paralens::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens::datastore::DataStore;
use paralens::reconstruction::ingestion::{
    ChainId, ChainProvider, ChainnodesProvider, HyperSyncProvider,
};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl};

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: ab_validate <tx_hash...> | --corpus");
        std::process::exit(2);
    }

    let tx_hashes: Vec<B256> = if args.iter().any(|a| a == "--corpus") {
        collect_corpus_tx_hashes()?
    } else {
        args.iter()
            .map(|a| {
                a.parse::<B256>()
                    .with_context(|| format!("bad tx hash {a}"))
            })
            .collect::<Result<_>>()?
    };
    eprintln!("ab_validate: {} transaction(s)", tx_hashes.len());

    let chain_id = ChainId::Ethereum;
    let chainnodes_url = trace_rpc_url_from_env().context(
        "trace RPC URL required (TRACE_RPC_URL / QUICKNODE_RPC_URL / CHAINNODES_API_KEY)",
    )?;
    let hypersync_url = std::env::var("HYPERSYNC_URL")
        .unwrap_or_else(|_| "https://eth-traces.hypersync.xyz".into());
    let store = DataStore::from_env(chain_id, &chainnodes_url, &hypersync_url, false, false)
        .context("open datastore")?;

    let geth = ChainnodesProvider::from_env_with_store(chain_id, Some(store.clone()))
        .map_err(|e| anyhow::anyhow!("geth provider: {e}"))?;
    let hypersync = HyperSyncProvider::from_env(chain_id, Some(store.clone()))
        .map_err(|e| anyhow::anyhow!("hypersync provider: {e}"))?;
    let registry_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/registry/ethereum_v1.yaml");
    let snapshot =
        load_registry_from_yaml(&registry_path).map_err(|e| anyhow::anyhow!("registry: {e}"))?;
    let registry = RegistryResolverImpl::new(snapshot);

    let mut matched = 0usize;
    let mut mismatched = 0usize;
    let mut errored = 0usize;

    for tx in &tx_hashes {
        let geth_res = classify(&geth, &registry, chain_id, *tx).await;
        let hs_res = classify(&hypersync, &registry, chain_id, *tx).await;
        match (geth_res, hs_res) {
            (Ok(a), Ok(b)) => {
                let diffs = diff(&a, &b);
                if diffs.is_empty() {
                    matched += 1;
                    println!("MATCH  {tx:#x}  {}", a.summary());
                } else {
                    mismatched += 1;
                    println!("DIFF   {tx:#x}");
                    println!("    geth:      {}", a.summary());
                    println!("    hypersync: {}", b.summary());
                    for d in diffs {
                        println!("    - {d}");
                    }
                    let ga = frame_sig(&a);
                    let gb = frame_sig(&b);
                    if ga != gb {
                        for line in sig_diff(&ga, &gb) {
                            println!("    frame {line}");
                        }
                    }
                    let la = log_frame_sig(&a);
                    let lb = log_frame_sig(&b);
                    if la != lb {
                        println!("    log->frame: geth {la:?}");
                        println!("    log->frame: hsy  {lb:?}");
                    }
                }
            }
            (g, h) => {
                errored += 1;
                println!("ERROR  {tx:#x}");
                if let Err(e) = g {
                    println!("    geth:      {e}");
                }
                if let Err(e) = h {
                    println!("    hypersync: {e}");
                }
            }
        }
    }

    println!("\n=== ab_validate: {matched} match, {mismatched} diff, {errored} error ===");
    if mismatched > 0 || errored > 0 {
        std::process::exit(1);
    }
    Ok(())
}

/// The classification facets we hold the two providers to.
struct Facets {
    intents: Vec<String>,
    motifs: Vec<String>,
    frame_count: usize,
    log_count: usize,
    movement_count: usize,
}

impl Facets {
    fn summary(&self) -> String {
        format!(
            "intents=[{}] motifs={} frames={} logs={} movements={}",
            self.intents.join(","),
            self.motifs.len(),
            self.frame_count,
            self.log_count,
            self.movement_count,
        )
    }
}

fn facets(a: &TransactionAnalysis) -> Facets {
    let mut intents: Vec<String> = a.intents.iter().map(|i| format!("{:?}", i.kind)).collect();
    intents.sort();
    let mut motifs: Vec<String> =
        a.l4.motifs
            .iter()
            .map(|m| format!("{:?}", m.kind))
            .collect();
    motifs.sort();
    Facets {
        intents,
        motifs,
        frame_count: a.attribution.frames.len(),
        log_count: a.attribution.attributed_logs.len(),
        movement_count: a.evidence.movements.economic.len(),
    }
}

fn diff(a: &TransactionAnalysis, b: &TransactionAnalysis) -> Vec<String> {
    let (fa, fb) = (facets(a), facets(b));
    let mut out = Vec::new();
    if fa.intents != fb.intents {
        out.push(format!("intents: {:?} vs {:?}", fa.intents, fb.intents));
    }
    if fa.motifs != fb.motifs {
        out.push(format!("motifs: {:?} vs {:?}", fa.motifs, fb.motifs));
    }
    if fa.frame_count != fb.frame_count {
        out.push(format!("frames: {} vs {}", fa.frame_count, fb.frame_count));
    }
    if fa.log_count != fb.log_count {
        out.push(format!("logs: {} vs {}", fa.log_count, fb.log_count));
    }
    if fa.movement_count != fb.movement_count {
        out.push(format!(
            "movements: {} vs {}",
            fa.movement_count, fb.movement_count
        ));
    }
    out
}

trait Summarize {
    fn summary(&self) -> String;
}
impl Summarize for TransactionAnalysis {
    fn summary(&self) -> String {
        facets(self).summary()
    }
}

/// Per-frame structural signature keyed by trace_address path.
fn frame_sig(a: &TransactionAnalysis) -> Vec<String> {
    a.attribution
        .frames
        .iter()
        .map(|f| {
            format!(
                "[{}] {:?} {:#x}->{} v={}",
                f.trace_address
                    .iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join("."),
                f.call_type,
                f.from,
                f.to.map(|t| format!("{t:#x}"))
                    .unwrap_or_else(|| "∅".into()),
                f.value,
            )
        })
        .collect()
}

fn sig_diff(a: &[String], b: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for s in a {
        if !b.contains(s) {
            out.push(format!("only-geth: {s}"));
        }
    }
    for s in b {
        if !a.contains(s) {
            out.push(format!("only-hsy:  {s}"));
        }
    }
    out
}

/// log_index -> frame_index, to expose attribution divergence.
fn log_frame_sig(a: &TransactionAnalysis) -> Vec<(u32, usize)> {
    let mut v: Vec<(u32, usize)> = a
        .attribution
        .attributed_logs
        .iter()
        .map(|l| (l.log_index, l.frame_index))
        .collect();
    v.sort();
    v
}

async fn classify<P: ChainProvider>(
    provider: &P,
    registry: &RegistryResolverImpl,
    chain_id: ChainId,
    tx: B256,
) -> Result<TransactionAnalysis> {
    // balance_diff intentionally omitted on both sides to isolate trace fidelity.
    analyze_transaction(
        provider,
        tx,
        AnalyzeOptions {
            chain_id,
            registry,
            classifier_version: 1,
            price_rpc_url: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))
}

fn collect_corpus_tx_hashes() -> Result<Vec<B256>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut hashes = Vec::new();
    collect_expected(&root, &mut hashes)?;
    hashes.sort();
    hashes.dedup();
    Ok(hashes)
}

fn collect_expected(dir: &Path, out: &mut Vec<B256>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_expected(&path, out)?;
        } else if path.file_name().and_then(|n| n.to_str()) == Some("expected.json") {
            let bytes = std::fs::read(&path)?;
            let value: serde_json::Value = serde_json::from_slice(&bytes)?;
            if let Some(hash) = value.get("tx_hash").and_then(|h| h.as_str()) {
                if let Ok(h) = hash.parse::<B256>() {
                    out.push(h);
                }
            }
        }
    }
    Ok(())
}
