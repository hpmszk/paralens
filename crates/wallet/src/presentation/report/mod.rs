//! Customer-facing wallet activity report: CSV (the product) + a one-page HTML
//! summary with a review queue.
//!
//! This module is a pure projection over already-classified
//! [`WalletClassifyRowV4`] rows — it performs no RPC and no classification. The
//! binary fetches + classifies, optionally resolves block timestamps, then hands
//! the rows here for rendering.
//!
//! CSV is hand-written with RFC-4180 quoting (see `csv_field`) to keep the
//! build dependency-free; dates are derived from unix timestamps with a small
//! civil-date conversion (see [`unix_to_ymd`]).

pub mod pnl;
mod wallet_intel;

pub use paralens_txn::presentation::labels::{intent_label, motif_label, protocol_label};
pub use pnl::{compute_portfolio_pnl, merge_latest_prices, PortfolioPnl};
pub use wallet_intel::{
    build_wallet_intel, render_ai_analyst_prompt, render_analytics_html, render_episodes_csv,
    render_intel_brief_md, render_intel_json, ArchetypeHypothesis, WalletIntelReport,
    WalletReportPaths,
};

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use crate::presentation::intel_row::{flatten_unpriced_assets, WalletClassifyRowV4};
use paralens_txn::presentation::economic::DisplayMoney;

/// Metadata describing the wallet and run, shown in the HTML header.
#[derive(Debug, Clone)]
pub struct ReportMeta {
    pub wallet: String,
    pub chain: String,
    /// Free-form "generated at" string (e.g. an ISO date). Display only.
    pub generated: String,
}

/// Aggregated, customer-facing summary derived from the classified rows.
#[derive(Debug, Clone)]
pub struct WalletReportSummary {
    pub total_txs: usize,
    pub classified_txs: usize,
    pub flagged_txs: usize,
    /// `(category_label, count)` sorted by count descending.
    pub breakdown: Vec<(String, usize)>,
    /// Sum of priced inflow across rows where USD was available.
    pub total_received_usd: f64,
    /// Sum of priced net (after gas) across rows where USD was available.
    pub net_usd: f64,
    /// Sum of priced gas across rows where USD was available.
    pub gas_usd: f64,
    /// Number of rows whose USD figure is partial because some assets are unpriced.
    pub unpriced_txs: usize,
    /// Earliest / latest resolved date (`YYYY-MM-DD`), if any rows carry one.
    pub period_start: Option<String>,
    pub period_end: Option<String>,
}

/// A transaction surfaced into the review queue, with the reasons it needs eyes.
#[derive(Debug, Clone)]
pub struct ReviewRow<'a> {
    pub row: &'a WalletClassifyRowV4,
    pub reasons: Vec<String>,
}

// ---------------------------------------------------------------------------
// Summary + review queue
// ---------------------------------------------------------------------------

/// A row is "classified" when the engine produced a confident, known category.
fn is_unclassified(row: &WalletClassifyRowV4) -> bool {
    row.intent == "UnknownComplexFlow" || row.intent_status == "UnknownComplex"
}

/// Reasons a transaction belongs in the review queue. Empty == trusted.
fn review_reasons(row: &WalletClassifyRowV4) -> Vec<String> {
    if !row.review_reasons.is_empty() {
        return row.review_reasons.split('|').map(str::to_string).collect();
    }
    let mut reasons = Vec::new();
    if is_unclassified(row) {
        reasons.push("unclassified".to_string());
    }
    if row.reverted {
        reasons.push("reverted".to_string());
    }
    if row.intent_confidence == "Medium" || row.intent_confidence == "Low" {
        reasons.push(format!(
            "{} confidence",
            row.intent_confidence.to_lowercase()
        ));
    }
    // actor != signer (and an actor was elected)
    if row.actor != "—" && row.actor != row.signer {
        reasons.push("actor ≠ signer".to_string());
    }
    if !row.unpriced_assets.is_empty() {
        reasons.push("unpriced tokens".to_string());
    }
    reasons
}

/// Parse a `DisplayMoney` like `"$469.48"`, `"$-328"`, or
/// `"$12.30 (1/2 tokens priced)"` into an `f64`. Returns `None` when the value
/// is unavailable or cannot be parsed — callers treat that as "excluded".
fn parse_money(money: &DisplayMoney) -> Option<f64> {
    if !money.available {
        return None;
    }
    // Cut any trailing annotation like " (1/2 tokens priced)", then drop the
    // currency symbol and thousands separators. Tolerates both "$-82000.00" (the
    // engine's form) and "-$82000.00".
    let head = money.text.split_whitespace().next().unwrap_or("");
    head.replace(['$', ','], "").parse::<f64>().ok()
}

#[must_use]
pub fn build_summary(rows: &[WalletClassifyRowV4]) -> WalletReportSummary {
    let mut breakdown_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut classified = 0usize;
    let mut flagged = 0usize;
    let mut total_received = 0.0;
    let mut net = 0.0;
    let mut gas = 0.0;
    let mut unpriced = 0usize;
    let mut period_start: Option<String> = None;
    let mut period_end: Option<String> = None;

    for row in rows {
        *breakdown_map.entry(category(row)).or_default() += 1;
        if !is_unclassified(row) {
            classified += 1;
        }
        if !review_reasons(row).is_empty() {
            flagged += 1;
        }
        if let Some(v) = parse_money(&row.received_usd) {
            total_received += v;
        }
        if let Some(v) = parse_money(&row.net_tx_usd) {
            net += v;
        }
        if let Some(v) = parse_money(&row.fee_usd) {
            gas += v;
        }
        if !row.unpriced_assets.is_empty() {
            unpriced += 1;
        }
        if !row.date.is_empty() {
            match &period_start {
                Some(start) if start.as_str() <= row.date.as_str() => {}
                _ => period_start = Some(row.date.clone()),
            }
            match &period_end {
                Some(end) if end.as_str() >= row.date.as_str() => {}
                _ => period_end = Some(row.date.clone()),
            }
        }
    }

    let mut breakdown: Vec<(String, usize)> = breakdown_map.into_iter().collect();
    breakdown.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    WalletReportSummary {
        total_txs: rows.len(),
        classified_txs: classified,
        flagged_txs: flagged,
        breakdown,
        total_received_usd: total_received,
        net_usd: net,
        gas_usd: gas,
        unpriced_txs: unpriced,
        period_start,
        period_end,
    }
}

/// The human-readable category for a row, falling back to the raw intent name if
/// the label was not populated (older rows / direct engine callers).
fn category(row: &WalletClassifyRowV4) -> String {
    if row.intent_label.is_empty() {
        row.intent.clone()
    } else {
        row.intent_label.clone()
    }
}

#[must_use]
pub fn review_queue(rows: &[WalletClassifyRowV4]) -> Vec<ReviewRow<'_>> {
    rows.iter()
        .filter_map(|row| {
            let reasons = review_reasons(row);
            (!reasons.is_empty()).then_some(ReviewRow { row, reasons })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

const CSV_HEADER: &[&str] = &[
    // v3 core (preserved for compatibility)
    "date",
    "block",
    "tx_hash",
    "category",
    "subcategory",
    "status",
    "confidence",
    "signer",
    "actor",
    "token_in",
    "token_out",
    "received_usd",
    "net_usd",
    "gas_usd",
    "priced_coverage",
    "flags",
    "etherscan_url",
    // schema + timing
    "schema_version",
    "block_timestamp",
    "reverted",
    // tx metadata
    "tx_to",
    "tx_value_wei",
    "execution_outcome",
    "wallet_address",
    "tx_index",
    // classification depth
    "intent_actor_matches_signer",
    "matched_rule",
    "structural_proof",
    "motifs",
    "fragments",
    "motif_details",
    "fragment_details",
    "behavioral_tags",
    "primary_motif_ids",
    "secondary_motif_ids",
    // economics
    "net_usd_before_gas",
    "structural_profit_usd",
    "structural_profit_native",
    "realized_pnl_native",
    "realized_pnl_usd",
    "realized_pnl_basis",
    "price_snapshot_id",
    "unpriced_assets",
    "warnings",
    "refusals",
    "review_reasons",
    // protocol intelligence
    "protocols",
    "routers",
    "contracts_called",
    "semantic_scopes",
    "flash_loan_provider",
    "bridge_contract",
    "registry_snapshot_id",
    "registry_coverage_pct",
    "unknown_contracts",
    "registry_conflicts_count",
    "structural_motifs_without_registry",
    // token intelligence (structured)
    "token_in_addrs",
    "token_in_syms",
    "token_in_amts",
    "token_out_addrs",
    "token_out_syms",
    "token_out_amts",
    "unique_tokens_count",
    "asset_relations",
    "nft_assets",
    // trace / complexity
    "frame_count",
    "max_call_depth",
    "economic_movements",
    "non_economic_movements",
    "internal_eth_transfer_count",
    "tvfg_nodes",
    "tvfg_edges",
    "unique_contracts_count",
    "contracts_created",
    "v4_pools",
    // gas + MEV indicators
    "gas_native",
    "gas_used",
    "priority_fee_per_gas",
    "has_flash_loan_motif",
    "has_cyclic_arbitrage",
    "has_cross_pool_convergence",
    "has_closed_value_flow",
    "protocol_fees_native",
    "flash_loan_fees_native",
    // Morpho protocol intelligence (market attribution)
    "morpho_market_ids",
    "morpho_actions",
    "morpho_on_behalf",
    "morpho_counterparties",
    "tx_selector",
    "reverted_market_id",
    "batch_legs",
];

/// RFC-4180 field quoting: wrap in double quotes and double any embedded quote
/// when the field contains a comma, quote, CR, or LF.
fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn csv_row(values: &[String]) -> String {
    values
        .iter()
        .map(|v| csv_field(v))
        .collect::<Vec<_>>()
        .join(",")
}

fn v4_csv_fields(row: &WalletClassifyRowV4) -> Vec<String> {
    vec![
        row.date.clone(),
        row.block_number.to_string(),
        row.hash.clone(),
        category(row),
        row.intent.clone(),
        row.intent_status.clone(),
        row.intent_confidence.clone(),
        row.signer.clone(),
        row.actor.clone(),
        row.token_in.clone(),
        row.token_out.clone(),
        row.received_usd.text.clone(),
        row.net_tx_usd.text.clone(),
        row.fee_usd.text.clone(),
        row.priced.clone(),
        row.flags.join("|"),
        row.etherscan_url.clone(),
        row.schema_version.to_string(),
        row.block_timestamp.to_string(),
        row.reverted.to_string(),
        row.tx_to.clone(),
        row.tx_value_wei.clone(),
        row.execution_outcome.clone(),
        row.wallet_address.clone(),
        row.tx_index.clone(),
        row.intent_actor_matches_signer.to_string(),
        row.matched_rule.clone(),
        row.structural_proof.clone(),
        row.motifs.clone(),
        row.fragments.clone(),
        row.motif_details.clone(),
        row.fragment_details.clone(),
        row.behavioral_tags.clone(),
        row.primary_motif_ids.clone(),
        row.secondary_motif_ids.clone(),
        row.net_usd_before_gas.text.clone(),
        row.structural_profit_usd.text.clone(),
        row.structural_profit_native.clone(),
        row.realized_pnl_native.clone(),
        row.realized_pnl_usd.text.clone(),
        row.realized_pnl_basis.clone(),
        row.price_snapshot_id.clone(),
        flatten_unpriced_assets(&row.unpriced_assets),
        row.warnings.join("|"),
        row.refusals.join("|"),
        row.review_reasons.clone(),
        row.protocols.clone(),
        row.routers.clone(),
        row.contracts_called.clone(),
        row.semantic_scopes.clone(),
        row.flash_loan_provider.clone(),
        row.bridge_contract.clone(),
        row.registry_snapshot_id.clone(),
        row.registry_coverage_pct.clone(),
        row.unknown_contracts.clone(),
        row.registry_conflicts_count.clone(),
        row.structural_motifs_without_registry.clone(),
        row.token_in_addrs.clone(),
        row.token_in_syms.clone(),
        row.token_in_amts.clone(),
        row.token_out_addrs.clone(),
        row.token_out_syms.clone(),
        row.token_out_amts.clone(),
        row.unique_tokens_count.clone(),
        row.asset_relations.clone(),
        row.nft_assets.clone(),
        row.frame_count.clone(),
        row.max_call_depth.clone(),
        row.economic_movements.clone(),
        row.non_economic_movements.clone(),
        row.internal_eth_transfer_count.clone(),
        row.tvfg_nodes.clone(),
        row.tvfg_edges.clone(),
        row.unique_contracts_count.clone(),
        row.contracts_created.clone(),
        row.v4_pools.clone(),
        row.gas_native.clone(),
        row.gas_used.clone(),
        row.priority_fee_per_gas.clone(),
        row.has_flash_loan_motif.clone(),
        row.has_cyclic_arbitrage.clone(),
        row.has_cross_pool_convergence.clone(),
        row.has_closed_value_flow.clone(),
        row.protocol_fees_native.clone(),
        row.flash_loan_fees_native.clone(),
        row.morpho_market_ids.clone(),
        row.morpho_actions.clone(),
        row.morpho_on_behalf.clone(),
        row.morpho_counterparties.clone(),
        row.tx_selector.clone(),
        row.reverted_market_id.clone(),
        row.batch_legs.clone(),
    ]
}

#[must_use]
pub fn render_csv(rows: &[WalletClassifyRowV4]) -> String {
    let mut out = String::new();
    out.push_str(
        &CSV_HEADER
            .iter()
            .map(|h| h.to_string())
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for row in rows {
        out.push_str(&csv_row(&v4_csv_fields(row)));
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn fmt_usd(value: f64) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    format!("{sign}${:.2}", value.abs())
}

#[must_use]
pub fn render_html(
    meta: &ReportMeta,
    rows: &[WalletClassifyRowV4],
    pnl: Option<&PortfolioPnl>,
) -> String {
    let summary = build_summary(rows);
    let queue = review_queue(rows);
    let classified_pct = if summary.total_txs == 0 {
        0.0
    } else {
        (summary.classified_txs as f64 / summary.total_txs as f64) * 100.0
    };

    let period = match (&summary.period_start, &summary.period_end) {
        (Some(start), Some(end)) => format!("{start} → {end}"),
        _ => "—".to_string(),
    };

    // Breakdown rows
    let mut breakdown_html = String::new();
    for (label, count) in &summary.breakdown {
        let pct = if summary.total_txs == 0 {
            0.0
        } else {
            (*count as f64 / summary.total_txs as f64) * 100.0
        };
        breakdown_html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{:.1}%</td></tr>",
            html_escape(label),
            count,
            pct
        ));
    }

    // Review queue rows
    let mut queue_html = String::new();
    for item in &queue {
        queue_html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td><a href=\"{}\">{}</a></td><td>{}</td><td class=\"flags\">{}</td></tr>",
            html_escape(&item.row.date),
            html_escape(&category(item.row)),
            html_escape(&item.row.etherscan_url),
            html_escape(&short_hash(&item.row.hash)),
            html_escape(&item.row.intent_confidence),
            html_escape(&item.reasons.join(", ")),
        ));
    }

    let pnl_section = match pnl {
        Some(pnl) => format!(
            r#"<h2>Profit &amp; loss (FIFO, on-chain prices)</h2>
<div class="cards">
  <div class="card"><div class="label">Realized PnL</div><div class="value">{realized}</div></div>
  <div class="card"><div class="label">Unrealized PnL</div><div class="value">{unrealized}</div></div>
  <div class="card"><div class="label">Disposals</div><div class="value">{disposals}</div></div>
</div>
<p class="meta">{note}</p>
"#,
            realized = html_escape(&pnl.realized_usd.text),
            unrealized = html_escape(&pnl.unrealized_usd.text),
            disposals = pnl.realized_disposals,
            note = html_escape(&pnl.note),
        ),
        None => String::new(),
    };

    let unpriced_caveat = if summary.unpriced_txs > 0 {
        format!(
            "<p class=\"warn\">⚠ {} transaction(s) contain unpriced tokens — USD figures are partial; see the CSV's <code>priced_coverage</code> column.</p>",
            summary.unpriced_txs
        )
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Paralens Wallet Activity Report — {wallet}</title>
<style>
  body {{ font-family: -apple-system, Segoe UI, Roboto, Helvetica, Arial, sans-serif;
         color: #1c2330; max-width: 880px; margin: 2rem auto; padding: 0 1rem; }}
  h1 {{ font-size: 1.4rem; margin-bottom: 0.2rem; }}
  h2 {{ font-size: 1.05rem; margin-top: 2rem; border-bottom: 2px solid #eef0f4; padding-bottom: 0.3rem; }}
  .meta {{ color: #5a6473; font-size: 0.9rem; }}
  table {{ border-collapse: collapse; width: 100%; margin-top: 0.6rem; font-size: 0.9rem; }}
  th, td {{ text-align: left; padding: 0.4rem 0.6rem; border-bottom: 1px solid #eef0f4; }}
  th {{ color: #5a6473; font-weight: 600; }}
  td.num {{ text-align: right; font-variant-numeric: tabular-nums; }}
  .cards {{ display: flex; gap: 1rem; margin-top: 0.8rem; flex-wrap: wrap; }}
  .card {{ background: #f7f8fa; border-radius: 8px; padding: 0.8rem 1rem; min-width: 130px; }}
  .card .label {{ color: #5a6473; font-size: 0.75rem; text-transform: uppercase; }}
  .card .value {{ font-size: 1.2rem; font-weight: 600; margin-top: 0.2rem; }}
  .warn {{ background: #fff7e6; border-left: 4px solid #f5a623; padding: 0.6rem 0.8rem;
          border-radius: 4px; font-size: 0.88rem; }}
  .flags {{ color: #b4541a; font-size: 0.82rem; }}
  a {{ color: #2f6fb0; text-decoration: none; }}
  code {{ background: #eef0f4; padding: 0 0.3rem; border-radius: 3px; }}
</style>
</head>
<body>
<h1>Wallet Activity Report</h1>
<p class="meta">Wallet: <code>{wallet}</code> &nbsp;·&nbsp; Chain: {chain} &nbsp;·&nbsp; Period: {period} &nbsp;·&nbsp; Generated: {generated}</p>

<div class="cards">
  <div class="card"><div class="label">Transactions</div><div class="value">{total}</div></div>
  <div class="card"><div class="label">Classified</div><div class="value">{classified} ({classified_pct:.0}%)</div></div>
  <div class="card"><div class="label">Flagged for review</div><div class="value">{flagged}</div></div>
</div>

<h2>Activity breakdown</h2>
<table>
  <thead><tr><th>Category</th><th class="num">Count</th><th class="num">% of total</th></tr></thead>
  <tbody>{breakdown_html}</tbody>
</table>

<h2>Estimated flow (priced transactions only)</h2>
<div class="cards">
  <div class="card"><div class="label">Total inflow (gross)</div><div class="value">{received}</div></div>
  <div class="card"><div class="label">Net (after gas)</div><div class="value">{net}</div></div>
  <div class="card"><div class="label">Gas paid</div><div class="value">{gas}</div></div>
</div>
{pnl_section}
{unpriced_caveat}

<h2>Review queue ({queue_len})</h2>
<p class="meta">Transactions the engine is not fully confident about. Visible uncertainty, not hidden gaps.</p>
<table>
  <thead><tr><th>Date</th><th>Category</th><th>Tx</th><th>Confidence</th><th>Why flagged</th></tr></thead>
  <tbody>{queue_html}</tbody>
</table>

<p class="meta" style="margin-top:2rem">Full per-transaction detail is in <code>wallet_report.csv</code>. Cross-transaction analytics: <code>wallet_intel_brief.md</code>, <code>wallet_analytics.html</code>, <code>wallet_episodes.csv</code>. Paste <code>ai_analyst_prompt.md</code> + brief into your AI analyst workflow.</p>
</body>
</html>
"#,
        wallet = html_escape(&meta.wallet),
        chain = html_escape(&meta.chain),
        generated = html_escape(&meta.generated),
        period = html_escape(&period),
        total = summary.total_txs,
        classified = summary.classified_txs,
        classified_pct = classified_pct,
        flagged = summary.flagged_txs,
        breakdown_html = breakdown_html,
        received = fmt_usd(summary.total_received_usd),
        net = fmt_usd(summary.net_usd),
        gas = fmt_usd(summary.gas_usd),
        pnl_section = pnl_section,
        unpriced_caveat = unpriced_caveat,
        queue_len = queue.len(),
        queue_html = queue_html,
    )
}

fn short_hash(hash: &str) -> String {
    if hash.len() > 12 {
        format!("{}…{}", &hash[..8], &hash[hash.len() - 4..])
    } else {
        hash.to_string()
    }
}

// ---------------------------------------------------------------------------
// Date helpers (no chrono dependency)
// ---------------------------------------------------------------------------

/// Convert a unix timestamp (seconds) to a `YYYY-MM-DD` UTC date string.
///
/// Uses Howard Hinnant's `civil_from_days` algorithm. Returns an empty string
/// for `0` (our "unresolved" sentinel).
#[must_use]
pub fn unix_to_ymd(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    let days = (ts / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

// ---------------------------------------------------------------------------
// Top-level write
// ---------------------------------------------------------------------------

/// Write wallet report artifacts into `dir`, creating the directory if needed.
pub fn write_report(
    dir: &Path,
    meta: &ReportMeta,
    rows: &[WalletClassifyRowV4],
    pnl: Option<&PortfolioPnl>,
) -> std::io::Result<WalletReportPaths> {
    std::fs::create_dir_all(dir)?;
    let csv_path = dir.join("wallet_report.csv");
    let html_path = dir.join("wallet_report.html");
    let intel_json_path = dir.join("wallet_intel.json");
    let intel_brief_path = dir.join("wallet_intel_brief.md");
    let analytics_html_path = dir.join("wallet_analytics.html");
    let episodes_csv_path = dir.join("wallet_episodes.csv");
    let ai_prompt_path = dir.join("ai_analyst_prompt.md");

    let mut csv_file = std::fs::File::create(&csv_path)?;
    csv_file.write_all(render_csv(rows).as_bytes())?;

    let mut html_file = std::fs::File::create(&html_path)?;
    html_file.write_all(render_html(meta, rows, pnl).as_bytes())?;

    let intel = build_wallet_intel(meta, rows, pnl);

    std::fs::write(&intel_json_path, render_intel_json(&intel))?;
    std::fs::write(&intel_brief_path, render_intel_brief_md(&intel))?;
    std::fs::write(&analytics_html_path, render_analytics_html(meta, &intel))?;
    std::fs::write(&episodes_csv_path, render_episodes_csv(&intel.episodes))?;
    std::fs::write(&ai_prompt_path, render_ai_analyst_prompt(meta, &intel))?;

    Ok(WalletReportPaths {
        csv: csv_path,
        html: html_path,
        intel_json: intel_json_path,
        intel_brief: intel_brief_path,
        analytics_html: analytics_html_path,
        episodes_csv: episodes_csv_path,
        ai_prompt: ai_prompt_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paralens_txn::presentation::economic::DisplayMoney;

    fn row(intent: &str, label: &str, confidence: &str) -> WalletClassifyRowV4 {
        WalletClassifyRowV4 {
            schema_version: WalletClassifyRowV4::SCHEMA_VERSION,
            hash: "0x1234567890abcdef1234567890abcdef".to_string(),
            intent: intent.to_string(),
            intent_label: label.to_string(),
            intent_status: "Proven".to_string(),
            intent_confidence: confidence.to_string(),
            signer: "0xabc".to_string(),
            actor: "0xabc".to_string(),
            block_number: 100,
            block_timestamp: 1_700_000_000,
            date: "2023-11-14".to_string(),
            reverted: false,
            token_in: "469.71 USDT".to_string(),
            token_out: "469.48 USDC".to_string(),
            fee_usd: DisplayMoney::zero(),
            received_usd: DisplayMoney::amount(
                &paralens_txn::l6_economic::policy::FixedPointAmount {
                    value: alloy_primitives::I256::try_from(46_971_000_000i64).unwrap(),
                    scale: 8,
                },
            ),
            net_tx_usd: DisplayMoney::zero(),
            priced: "2/2".to_string(),
            flags: vec!["ok".to_string()],
            motifs: String::new(),
            fragments: String::new(),
            gas_native: "0".to_string(),
            etherscan_url: "https://etherscan.io/tx/0x1234".to_string(),
            unpriced_assets: Vec::new(),
            warnings: Vec::new(),
            refusals: Vec::new(),
            legacy_pnl_usd: None,
            tx_to: String::new(),
            tx_value_wei: String::new(),
            execution_outcome: "Success".to_string(),
            intent_actor_matches_signer: true,
            matched_rule: String::new(),
            motif_details: String::new(),
            behavioral_tags: String::new(),
            primary_motif_ids: String::new(),
            net_usd_before_gas: DisplayMoney::zero(),
            structural_profit_usd: DisplayMoney::zero(),
            structural_profit_native: String::new(),
            realized_pnl_native: String::new(),
            realized_pnl_usd: DisplayMoney::zero(),
            realized_pnl_basis: String::new(),
            price_snapshot_id: String::new(),
            review_reasons: String::new(),
            protocols: String::new(),
            routers: String::new(),
            contracts_called: String::new(),
            semantic_scopes: String::new(),
            token_in_addrs: String::new(),
            token_in_syms: String::new(),
            token_in_amts: String::new(),
            token_out_addrs: String::new(),
            token_out_syms: String::new(),
            token_out_amts: String::new(),
            unique_tokens_count: String::new(),
            unique_contracts_count: String::new(),
            frame_count: String::new(),
            max_call_depth: String::new(),
            economic_movements: String::new(),
            tvfg_edges: String::new(),
            registry_coverage_pct: String::new(),
            unknown_contracts: String::new(),
            registry_snapshot_id: String::new(),
            flash_loan_provider: String::new(),
            bridge_contract: String::new(),
            gas_used: String::new(),
            priority_fee_per_gas: String::new(),
            has_flash_loan_motif: "false".to_string(),
            has_cyclic_arbitrage: "false".to_string(),
            has_cross_pool_convergence: "false".to_string(),
            has_closed_value_flow: "false".to_string(),
            asset_relations: String::new(),
            contracts_created: String::new(),
            internal_eth_transfer_count: String::new(),
            non_economic_movements: String::new(),
            tvfg_nodes: String::new(),
            protocol_fees_native: String::new(),
            flash_loan_fees_native: String::new(),
            structural_motifs_without_registry: String::new(),
            registry_conflicts_count: String::new(),
            nft_assets: String::new(),
            v4_pools: String::new(),
            structural_proof: String::new(),
            secondary_motif_ids: String::new(),
            fragment_details: String::new(),
            wallet_address: String::new(),
            tx_index: String::new(),
            morpho_market_ids: String::new(),
            morpho_actions: String::new(),
            morpho_on_behalf: String::new(),
            morpho_counterparties: String::new(),
            tx_selector: String::new(),
            reverted_market_id: String::new(),
            batch_legs: String::new(),
        }
    }

    #[test]
    fn parse_money_handles_engine_formats() {
        assert_eq!(parse_money(&money_text("$469.71")), Some(469.71));
        // Engine form for negatives: dollar-then-minus.
        assert_eq!(parse_money(&money_text("$-82000.00")), Some(-82000.0));
        // Partial-pricing annotation is ignored.
        assert_eq!(
            parse_money(&money_text("$172.15 (1/2 tokens priced)")),
            Some(172.15)
        );
        assert_eq!(parse_money(&DisplayMoney::unavailable("reverted")), None);
    }

    fn money_text(text: &str) -> DisplayMoney {
        DisplayMoney {
            text: text.to_string(),
            available: true,
            reason: None,
        }
    }

    #[test]
    fn unix_to_ymd_known_dates() {
        assert_eq!(unix_to_ymd(0), "");
        assert_eq!(unix_to_ymd(1_700_000_000), "2023-11-14");
        assert_eq!(unix_to_ymd(1_577_836_800), "2020-01-01");
    }

    #[test]
    fn csv_quotes_embedded_commas() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("she said \"hi\""), "\"she said \"\"hi\"\"\"");
    }

    #[test]
    fn csv_v4_schema_has_intel_columns() {
        assert!(CSV_HEADER.contains(&"behavioral_tags"));
        assert!(CSV_HEADER.contains(&"protocols"));
        assert!(CSV_HEADER.contains(&"structural_profit_usd"));
        assert!(CSV_HEADER.contains(&"realized_pnl_native"));
        assert!(CSV_HEADER.contains(&"unknown_contracts"));
        assert!(CSV_HEADER.contains(&"wallet_address"));
        assert!(CSV_HEADER.contains(&"morpho_market_ids"));
        assert!(CSV_HEADER.contains(&"morpho_actions"));
        assert!(CSV_HEADER.contains(&"tx_selector"));
        assert!(CSV_HEADER.contains(&"reverted_market_id"));
        assert!(CSV_HEADER.contains(&"batch_legs"));
        assert_eq!(CSV_HEADER.len(), 92);
    }

    #[test]
    fn csv_v4_preserves_legacy_prefix_columns() {
        let legacy: [&str; 17] = [
            "date",
            "block",
            "tx_hash",
            "category",
            "subcategory",
            "status",
            "confidence",
            "signer",
            "actor",
            "token_in",
            "token_out",
            "received_usd",
            "net_usd",
            "gas_usd",
            "priced_coverage",
            "flags",
            "etherscan_url",
        ];
        for (index, name) in legacy.iter().enumerate() {
            assert_eq!(
                CSV_HEADER[index], *name,
                "legacy column order drift at {index}"
            );
        }
    }

    #[test]
    fn csv_has_header_and_one_row_per_tx() {
        let rows = vec![
            row("Swap", "Swap", "High"),
            row("UnknownComplexFlow", "Unclassified", "Low"),
        ];
        let csv = render_csv(&rows);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3); // header + 2 rows
        assert!(lines[0].starts_with("date,block,tx_hash,category"));
        assert!(lines[0].contains("schema_version"));
        assert!(lines[0].contains("behavioral_tags"));
        assert_eq!(CSV_HEADER.len(), v4_csv_fields(&rows[0]).len());
    }

    #[test]
    fn summary_counts_and_review_queue() {
        let rows = vec![
            row("Swap", "Swap", "High"),
            row("UnknownComplexFlow", "Unclassified", "Low"),
        ];
        let summary = build_summary(&rows);
        assert_eq!(summary.total_txs, 2);
        assert_eq!(summary.classified_txs, 1);
        // The unclassified + low-confidence row is flagged.
        assert_eq!(summary.flagged_txs, 1);
        assert_eq!(review_queue(&rows).len(), 1);
    }

    #[test]
    fn html_renders_without_panicking() {
        let rows = vec![row("Swap", "Swap", "High")];
        let meta = ReportMeta {
            wallet: "0xabc".to_string(),
            chain: "Ethereum Mainnet".to_string(),
            generated: "2026-06-10".to_string(),
        };
        let html = render_html(&meta, &rows, None);
        assert!(html.contains("Wallet Activity Report"));
        assert!(html.contains("Activity breakdown"));
        assert!(html.contains("Review queue"));
        // No PnL block without engine input.
        assert!(!html.contains("Profit &amp; loss"));

        // With PnL, the section renders.
        let pnl = PortfolioPnl {
            realized_usd: DisplayMoney::amount(
                &paralens_txn::l6_economic::policy::FixedPointAmount {
                    value: alloy_primitives::I256::try_from(500_000_000i64).unwrap(),
                    scale: 8,
                },
            ),
            unrealized_usd: DisplayMoney::unavailable("no open inventory"),
            realized_disposals: 1,
            realized_events: Vec::new(),
            note: "test note".into(),
        };
        let html = render_html(&meta, &rows, Some(&pnl));
        assert!(html.contains("Profit &amp; loss"));
        assert!(html.contains("Realized PnL"));
    }
}
