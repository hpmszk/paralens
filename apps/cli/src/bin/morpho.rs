//! `morpho` — build Morpho protocol intelligence from a classified activity feed.
//!
//! Pipeline:
//!   1. `fetch_wallet 0xBBBB…EEFFCb --report tmp/morpho-blue`  (protocol-scoped
//!      fetch: fetch_wallet pointed at the Morpho singleton classifies every tx
//!      touching it — reusing the same HyperSync machinery, no new fetch code).
//!   2. `morpho --from-report tmp/morpho-blue [--top 25] [--out protocol_intel.json]`
//!      aggregates that feed into usage/flow intelligence + a smart-money
//!      leaderboard.
//!
//! Everything after step 1 is offline over the report CSV.

use std::path::{Path, PathBuf};
use std::process;

use anyhow::{bail, Context, Result};

use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{load_protocol_txs_from_csv, ProtocolDefinition, ProtocolIntelReport};

struct Args {
    report: PathBuf,
    top: usize,
    out: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut report = None;
    let mut top = 25usize;
    let mut out = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--from-report" => report = Some(PathBuf::from(it.next().context("--from-report needs a path")?)),
            "--top" => top = it.next().context("--top needs a number")?.parse().context("invalid --top")?,
            "--out" => out = Some(PathBuf::from(it.next().context("--out needs a path")?)),
            "-h" | "--help" => {
                eprintln!("morpho --from-report <dir|wallet_report.csv> [--top N] [--out protocol_intel.json]");
                process::exit(0);
            }
            other => bail!("unexpected argument `{other}`"),
        }
    }
    Ok(Args {
        report: report.context("--from-report <dir|csv> is required")?,
        top,
        out,
    })
}

/// A report path may be a directory (holding `wallet_report.csv`) or the CSV.
fn resolve_csv(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.join("wallet_report.csv")
    } else {
        path.to_path_buf()
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = parse_args()?;
    let registry = load_embedded_ethereum_registry()?;
    let def = ProtocolDefinition::morpho(&registry);
    if def.contracts.is_empty() {
        bail!("Morpho has no registered contracts — check the registry");
    }

    let csv = resolve_csv(&args.report);
    let txs = load_protocol_txs_from_csv(&csv)?;
    eprintln!(
        "morpho: loaded {} tx(s) from {}; {} Morpho contract(s)",
        txs.len(),
        csv.display(),
        def.contracts.len()
    );

    let report = ProtocolIntelReport::build(&def, &txs, args.top);

    // Human summary.
    let u = &report.usage;
    println!("\n■ Morpho Blue — protocol intelligence");
    println!(
        "  observed: {} txs, {} users, {} actors ({} reverted, {:.0}% priced)",
        report.observed_txs, u.unique_users, u.unique_actors, u.reverted_txs, u.priced_tx_pct
    );
    if let Some(net) = u.net_usd_total {
        println!("  net USD flow (priced): ${net:.0}");
    }
    println!("  top intents:");
    for i in u.intents.iter().take(6) {
        println!("    {:<24} {:>4}  ({:.0}%)", i.key, i.count, i.pct);
    }
    println!("  top users:");
    for (n, w) in report.smart_money.iter().take(10).enumerate() {
        let pnl = w
            .realized_pnl_usd
            .map(|v| format!("pnl ${v:.0}"))
            .unwrap_or_else(|| "pnl —".to_string());
        println!(
            "    {:>2}. {}  {} txs, {}, top={}",
            n + 1,
            w.wallet,
            w.tx_count,
            pnl,
            w.top_intent
        );
    }
    println!();

    let json = report.to_json()?;
    match &args.out {
        Some(path) => {
            std::fs::write(path, &json).with_context(|| format!("write {}", path.display()))?;
            eprintln!("morpho: wrote {}", path.display());
        }
        None => println!("{json}"),
    }
    Ok(())
}
