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
use serde::Serialize;

use paralens::registry::load_embedded_ethereum_registry;
use paralens_protocol::{load_protocol_txs_from_csv, ProtocolDefinition, ProtocolIntelReport};

struct Args {
    report: PathBuf,
    top: usize,
    out: Option<PathBuf>,
    markets: bool,
    brief: Option<PathBuf>,
    baseline: Option<PathBuf>,
    profiles: Option<PathBuf>,
    reconcile_dir: Option<PathBuf>,
    books: Vec<String>,
    replay: bool,
}

#[derive(Debug, Serialize)]
struct ReplayFinding {
    date: String,
    severity: String,
    kind: String,
    subject: Option<String>,
    headline: String,
    basis: String,
}

#[derive(Debug, Serialize)]
struct ReplayDeviation {
    date: String,
    severity: String,
    kind: String,
    subject: String,
    observed: f64,
    baseline_mean: Option<f64>,
    z: Option<f64>,
    message: String,
}

#[derive(Debug, Serialize)]
struct ReplayTimeline {
    dates_evaluated: usize,
    findings: Vec<ReplayFinding>,
    deviations: Vec<ReplayDeviation>,
}

fn parse_args() -> Result<Args> {
    let mut report = None;
    let mut top = 25usize;
    let mut out = None;
    let mut markets = false;
    let mut brief: Option<PathBuf> = None;
    let mut baseline: Option<PathBuf> = None;
    let mut profiles: Option<PathBuf> = None;
    let mut reconcile_dir: Option<PathBuf> = None;
    let mut books = Vec::new();
    let mut replay = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--from-report" => report = Some(PathBuf::from(it.next().context("--from-report needs a path")?)),
            "--top" => top = it.next().context("--top needs a number")?.parse().context("invalid --top")?,
            "--out" => out = Some(PathBuf::from(it.next().context("--out needs a path")?)),
            "--markets" => markets = true,
            "--baseline" => baseline = Some(PathBuf::from(it.next().context("--baseline needs a directory")?)),
            "--brief" => brief = Some(PathBuf::from(it.next().context("--brief needs an output path")?)),
            "--profiles" => profiles = Some(PathBuf::from(it.next().context("--profiles needs a directory")?)),
            "--reconcile-dir" => reconcile_dir = Some(PathBuf::from(it.next().context("--reconcile-dir needs a directory")?)),
            "--book" => books.push(it.next().context("--book needs a vault address")?.to_ascii_lowercase()),
            "--replay" => replay = true,
            "--enrich-top" => top = it.next().context("--enrich-top needs a number")?.parse().context("invalid --enrich-top")?,
            "-h" | "--help" => {
                eprintln!(
                    "morpho --from-report <dir|wallet_report.csv> [--markets] [--top N] [--enrich-top N] [--out protocol_intel.json]\n\
                     \n\
                     --markets        print the per-market wedge view (flows, concentration,\n\
                     \x20                liquidation forensics). Labels resolve when the report dir\n\
                     \x20                holds a market_registry.json (CreateMarket scan / on-chain dump).\n\
                     --profiles <dir> write per-wallet behavioral profiles for the top-N\n\
                     \x20                leaderboard wallets (drill-down artifacts).\n\
                     --reconcile-dir <dir> read reconcile verdict JSONs (<address>.json) and\n\
                     \x20                stamp verified/drift onto the leaderboard + profiles.\n\
                     --book <vault>     write a vault-scoped book_<vault>.json alert view.\n\
                     --replay           write alert_timeline.json and alert_timeline.md."
                );
                process::exit(0);
            }
            other => bail!("unexpected argument `{other}`"),
        }
    }
    Ok(Args {
        report: report.context("--from-report <dir|csv> is required")?,
        top,
        out,
        markets,
        brief,
        baseline,
        profiles,
        reconcile_dir,
        books,
        replay,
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

    // Market labels resolve when the report dir carries a market_registry.json
    // (built from a CreateMarket scan or a cached on-chain dump). Absent → ids
    // stay honestly unresolved.
    let market_registry = args
        .report
        .is_dir()
        .then(|| args.report.join("market_registry.json"))
        .filter(|p| p.exists())
        .and_then(|p| paralens::morpho::MarketRegistry::load_json(&p).ok());
    if market_registry.is_some() {
        eprintln!("morpho: market_registry.json loaded (labels enabled)");
    }

    // Vault coverage comes from the discovered factory registry
    // (vault_registry.json, built by morpho_registry's CreateMetaMorpho scan);
    // the hand-curated YAML entries are a display-name overlay on top, so a
    // pinned name wins but never limits which vaults are tracked.
    let mut vault_labels: std::collections::BTreeMap<String, String> = args
        .report
        .is_dir()
        .then(|| args.report.join("vault_registry.json"))
        .filter(|p| p.exists())
        .and_then(|p| paralens::morpho::VaultRegistry::load_json(&p).ok())
        .map(|vaults| {
            vaults
                .vaults
                .keys()
                .map(|address| {
                    let key = format!("{address:#x}");
                    (key.clone(), vaults.label(address).unwrap_or(key))
                })
                .collect()
        })
        .unwrap_or_default();
    if !vault_labels.is_empty() {
        eprintln!(
            "morpho: vault_registry.json loaded ({} vault(s) discovered)",
            vault_labels.len()
        );
    }
    // Curated names ("Steakhouse USDC (steakUSDC)") from the YAML registry,
    // keyed by lowercase address; the leading source_note sentence is the name.
    for e in registry.contracts_by_protocol(1, "metamorpho") {
        let name = e
            .source_note
            .as_deref()
            .and_then(|n| n.split(". ").next())
            .unwrap_or_default()
            .to_string();
        let key = format!("{:#x}", e.address);
        let label = if name.is_empty() { key.clone() } else { name };
        vault_labels.insert(key, label);
    }

    // Token symbols come from the registry itself (persisted by morpho_registry's
    // one-time symbol() resolution pass), keeping this aggregator fully offline.
    let symbol_of = |a: alloy_primitives::Address| -> Option<String> {
        market_registry.as_ref().and_then(|r| r.symbol_of(a))
    };
    let mut report = ProtocolIntelReport::build_v2(
        &def, &txs, args.top, market_registry.as_ref(), &symbol_of, &vault_labels,
    );

    // Baseline mode: detect z-scored deviations vs the rolling store, then fold
    // this window in and persist — the next run's baseline includes today.
    if let Some(dir) = &args.baseline {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let path = dir.join("baselines.json");
        let mut store = if path.exists() {
            paralens_protocol::BaselineStore::load_json(&path)?
        } else {
            paralens_protocol::BaselineStore::new()
        };
        report.deviations = paralens_protocol::detect_and_update(&report, &mut store);
        // Wallet-level behavior breaks (flow vs the wallet's own baseline,
        // dormant whales returning) ride the same store and honesty rules.
        report
            .deviations
            .extend(paralens_protocol::detect_wallet_deviations(&report, &txs, &mut store));
        store.save_json(&path)?;
        eprintln!(
            "morpho: baseline updated ({}); {} deviation(s)",
            path.display(),
            report.deviations.len()
        );
        for d in &report.deviations {
            println!("  DEVIATION [{}] {}", d.severity.to_uppercase(), d.message);
        }
    }

    // Reconcile verdicts (produced by scripts/reconcile_top.sh → reconcile
    // --out) stamp verified/drift onto the leaderboard. Verdicts are read as
    // plain JSON so a missing or malformed file simply leaves "unverified".
    if let Some(dir) = &args.reconcile_dir {
        let mut stamped = 0usize;
        for u in report.users.top_wallets.iter_mut() {
            let path = dir.join(format!("{}.json", u.wallet));
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
            let (Some(checked), Some(drift_count)) = (v["checked"].as_u64(), v["drift_count"].as_u64())
            else {
                continue;
            };
            if checked == 0 {
                continue;
            }
            u.reconcile_status =
                if drift_count == 0 { "verified" } else { "drift" }.to_string();
            u.drifted_assets = Some(drift_count as usize);
            stamped += 1;
        }
        report.data_quality.reconciled_wallets = report
            .users
            .top_wallets
            .iter()
            .filter(|u| u.reconcile_status == "verified")
            .count();
        eprintln!("morpho: {stamped} reconcile verdict(s) applied from {}", dir.display());
    }

    // Per-wallet behavioral profiles for the leaderboard — the drill-down
    // artifacts behind /protocol/morpho/wallet/{address}.
    if let Some(dir) = &args.profiles {
        let label_of = |id: &str| -> Option<String> {
            let reg = market_registry.as_ref()?;
            let parsed: alloy_primitives::B256 = id.parse().ok()?;
            match reg.label(&parsed, &symbol_of) {
                (label, paralens::morpho::LabelConfidence::Resolved) => Some(label),
                _ => None,
            }
        };
        let wallets: Vec<String> =
            report.users.top_wallets.iter().map(|u| u.wallet.clone()).collect();
        let mut profiles = paralens_protocol::build_wallet_profiles(
            &txs,
            &def,
            &wallets,
            &label_of,
            report.usage.priced_tx_pct,
        );
        for p in &mut profiles {
            let user = report.users.top_wallets.iter_mut().find(|u| u.wallet == p.wallet);
            if let Some(u) = user {
                // Verdicts stamped above flow into the profile artifact too.
                if u.reconcile_status != "unverified" {
                    p.reconcile = Some(paralens_protocol::ReconcileSummary {
                        status: u.reconcile_status.clone(),
                        drifted_assets: u.drifted_assets.unwrap_or(0),
                        note: "replay covers the Morpho-scoped feed only; activity outside \
                               the protocol is not observed"
                            .to_string(),
                    });
                }
                u.apply_profile(p);
            }
            write_atomic(
                &dir.join(format!("{}.json", p.wallet)),
                serde_json::to_string_pretty(p)?.as_bytes(),
            )
            .with_context(|| format!("write profile {}", p.wallet))?;
        }
        eprintln!("morpho: wrote {} wallet profile(s) to {}", profiles.len(), dir.display());
    }

    // Findings run after deviations so baseline breaks can feed the strip.
    report.findings = paralens_protocol::build_findings(&report);
    for f in &report.findings {
        println!("  FINDING [{}] {}", f.severity.to_uppercase(), f.headline);
    }

    let report_out_dir = || -> PathBuf {
        if args.report.is_dir() {
            args.report.clone()
        } else {
            args.report.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
        }
    };

    if args.replay {
        let mut dates: Vec<String> = txs.iter().filter(|t| !t.date.is_empty()).map(|t| t.date.clone()).collect();
        dates.sort();
        dates.dedup();
        let mut store = paralens_protocol::BaselineStore::new();
        let mut timeline = ReplayTimeline {
            dates_evaluated: 0,
            findings: Vec::new(),
            deviations: Vec::new(),
        };
        for date in &dates {
            let window: Vec<_> = txs
                .iter()
                .filter(|tx| tx.date.as_str() <= date.as_str())
                .cloned()
                .collect();
            let mut day_report = ProtocolIntelReport::build_v2(
                &def,
                &window,
                args.top,
                market_registry.as_ref(),
                &symbol_of,
                &vault_labels,
            );
            day_report.deviations = paralens_protocol::detect_and_update(&day_report, &mut store);
            day_report
                .deviations
                .extend(paralens_protocol::detect_wallet_deviations(&day_report, &window, &mut store));
            day_report.findings = paralens_protocol::build_findings(&day_report);
            timeline.dates_evaluated += 1;
            timeline.findings.extend(day_report.findings.into_iter().map(|f| ReplayFinding {
                date: date.clone(),
                severity: f.severity,
                kind: f.kind,
                subject: f.subject,
                headline: f.headline,
                basis: f.basis,
            }));
            timeline.deviations.extend(day_report.deviations.into_iter().map(|d| ReplayDeviation {
                date: date.clone(),
                severity: d.severity,
                kind: d.kind,
                subject: d.subject,
                observed: d.observed,
                baseline_mean: d.baseline_mean,
                z: d.z,
                message: d.message,
            }));
        }
        let out_dir = report_out_dir();
        let json_path = out_dir.join("alert_timeline.json");
        write_atomic(&json_path, serde_json::to_string_pretty(&timeline)?.as_bytes())
            .with_context(|| format!("write {}", json_path.display()))?;
        let md_path = out_dir.join("alert_timeline.md");
        write_atomic(&md_path, render_timeline_markdown(&timeline).as_bytes())
            .with_context(|| format!("write {}", md_path.display()))?;
        println!(
            "  REPLAY: {} day(s), {} finding(s), {} deviation(s) -> {}",
            timeline.dates_evaluated,
            timeline.findings.len(),
            timeline.deviations.len(),
            json_path.display()
        );
    }

    if !args.books.is_empty() {
        let book = paralens_protocol::build_book_report(&report, &args.books);
        let out_dir = report_out_dir();
        let name = if args.books.len() == 1 {
            format!("book_{}.json", args.books[0])
        } else {
            "book_multi.json".to_string()
        };
        let path = out_dir.join(name);
        write_atomic(&path, serde_json::to_string_pretty(&book)?.as_bytes())
            .with_context(|| format!("write {}", path.display()))?;
        println!(
            "  BOOK: {} vault(s), {} market(s), {} finding(s) -> {}",
            book.vaults.len(),
            book.market_count,
            book.findings.len(),
            path.display()
        );
    }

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
    println!("  cohorts:");
    for (cohort, count) in &report.users.cohorts {
        println!("    {cohort:<20} {count:>4}");
    }
    println!(
        "  user concentration: top1 {:.0}% · top10 {:.0}% · top25 {:.0}% of priced flow",
        report.users.concentration_top1_pct,
        report.users.concentration_top10_pct,
        report.users.concentration_top25_pct
    );
    println!("  top users:");
    for (n, u) in report.users.top_wallets.iter().take(10).enumerate() {
        let flow = u
            .flow_usd
            .map(|v| format!("${v:.0} flow"))
            .unwrap_or_else(|| "flow —".to_string());
        let pnl = u
            .realized_pnl_usd
            .map(|v| format!("pnl ${v:.0}"))
            .unwrap_or_else(|| "pnl —".to_string());
        println!(
            "    {:>2}. {}  [{}] {} txs, {}, {}, {} ({})",
            n + 1,
            u.wallet,
            u.cohort.as_str(),
            u.tx_count,
            flow,
            pnl,
            u.top_action,
            u.reconcile_status,
        );
    }
    println!();

    if args.markets {
        println!("■ Markets ({} attributed)", report.markets.len());
        for m in report.markets.iter().take(15) {
            let net = m
                .net_flow_usd
                .map(|v| format!("net ${v:+.0}"))
                .unwrap_or_else(|| "net —".to_string());
            println!(
                "  {:<28} {:>4} actions, {:>3} users, {}, top1-exit {:.0}%  [{}] {}",
                m.label,
                m.actions_total,
                m.unique_users,
                net,
                m.concentration.top1_withdraw_pct,
                m.trend,
                if m.label_confidence == "unresolved" { "(id unresolved)" } else { "" },
            );
        }
        let l = &report.liquidations;
        println!(
            "■ Liquidations: {} total ({} inside batches, {} failed attempts{})",
            l.total,
            l.batch_embedded,
            l.failed_attempts,
            if l.failed_cluster { " — CLUSTER" } else { "" },
        );
        for s in l.by_liquidator.iter().take(5) {
            println!(
                "    {}  {} liqs across {} market(s), revert rate {:.0}%",
                s.wallet,
                s.liquidations,
                s.markets.len(),
                100.0 * s.revert_rate
            );
        }
        if !report.vaults.is_empty() {
            println!("■ Vaults (allocator rotation)");
            for v in report.vaults.iter().take(10) {
                let net = v.net_flow_usd.map(|x| format!("net ${x:+.0}")).unwrap_or_else(|| "net —".into());
                println!("  {:<34} {:>3} actions, {}, {} market(s)", v.name, v.actions_total, net, v.allocation_changes.len());
            }
        }
        if !report.risk.exit_pressure_markets.is_empty() {
            println!("■ EXIT PRESSURE: {:?}", report.risk.exit_pressure_markets);
        }
        for c in &report.data_quality.caveats {
            println!("  caveat: {c}");
        }
        println!();
    }

    if let Some(path) = &args.brief {
        let title = format!("Morpho Blue — Protocol Intelligence Brief");
        write_atomic(path, paralens_protocol::render_brief(&report, &title).as_bytes())
            .with_context(|| format!("write {}", path.display()))?;
        eprintln!("morpho: wrote brief {}", path.display());
    }

    let json = report.to_json()?;
    match &args.out {
        Some(path) => {
            write_atomic(path, json.as_bytes())
                .with_context(|| format!("write {}", path.display()))?;
            eprintln!("morpho: wrote {}", path.display());
        }
        None => println!("{json}"),
    }
    Ok(())
}

/// Write via tmp + rename so a concurrently serving API (which hot-reloads
/// `protocol_intel.json` by mtime) never reads a torn file.
fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp{}", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn render_timeline_markdown(timeline: &ReplayTimeline) -> String {
    let mut out = String::new();
    out.push_str("# Morpho Alert Replay\n\n");
    out.push_str(&format!(
        "Evaluated {} day(s). Findings: {}. Deviations: {}.\n\n",
        timeline.dates_evaluated,
        timeline.findings.len(),
        timeline.deviations.len()
    ));
    if timeline.findings.is_empty() && timeline.deviations.is_empty() {
        out.push_str("No alerts fired in the replay window.\n");
        return out;
    }
    for f in &timeline.findings {
        out.push_str(&format!(
            "- {} [{}] {}: {}",
            f.date,
            f.severity.to_uppercase(),
            f.kind,
            f.headline
        ));
        if let Some(subject) = &f.subject {
            out.push_str(&format!(" ({subject})"));
        }
        out.push('\n');
    }
    for d in &timeline.deviations {
        out.push_str(&format!(
            "- {} [{}] {}: {}",
            d.date,
            d.severity.to_uppercase(),
            d.kind,
            d.message
        ));
        if let Some(z) = d.z {
            out.push_str(&format!(" ({z:.1} sigma)"));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_markdown_renders_synthetic_alert_timeline() {
        let timeline = ReplayTimeline {
            dates_evaluated: 2,
            findings: vec![ReplayFinding {
                date: "2026-06-02".to_string(),
                severity: "high".to_string(),
                kind: "failed_liquidations".to_string(),
                subject: Some("0xmarket".to_string()),
                headline: "0xmarket: 3 failed liquidation attempt(s)".to_string(),
                basis: "synthetic basis".to_string(),
            }],
            deviations: vec![ReplayDeviation {
                date: "2026-06-02".to_string(),
                severity: "high".to_string(),
                kind: "bad_debt_realized".to_string(),
                subject: "0xmarket".to_string(),
                observed: 1_000.0,
                baseline_mean: Some(0.0),
                z: Some(4.2),
                message: "$1000 bad debt realized".to_string(),
            }],
        };
        let md = render_timeline_markdown(&timeline);
        assert!(md.contains("Evaluated 2 day(s)"));
        assert!(md.contains("failed_liquidations"));
        assert!(md.contains("bad_debt_realized"));
        assert!(md.contains("4.2 sigma"));
    }
}
