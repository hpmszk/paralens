//! Customer-facing wallet activity report: CSV (the product) + a one-page HTML
//! summary with a review queue.
//!
//! This module is a pure projection over already-classified
//! [`WalletClassifyRowV2`] rows — it performs no RPC and no classification. The
//! binary fetches + classifies, optionally resolves block timestamps, then hands
//! the rows here for rendering.
//!
//! CSV is hand-written with RFC-4180 quoting (see [`csv_field`]) to keep the
//! build dependency-free; dates are derived from unix timestamps with a small
//! civil-date conversion (see [`unix_to_ymd`]).

mod labels;
pub mod pnl;

pub use labels::intent_label;
pub use pnl::{compute_portfolio_pnl, merge_latest_prices, PortfolioPnl};

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::presentation::economic::{DisplayMoney, WalletClassifyRowV2};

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
    pub row: &'a WalletClassifyRowV2,
    pub reasons: Vec<String>,
}

// ---------------------------------------------------------------------------
// Summary + review queue
// ---------------------------------------------------------------------------

/// A row is "classified" when the engine produced a confident, known category.
fn is_unclassified(row: &WalletClassifyRowV2) -> bool {
    row.intent == "UnknownComplexFlow" || row.intent_status == "UnknownComplex"
}

/// Reasons a transaction belongs in the review queue. Empty == trusted.
fn review_reasons(row: &WalletClassifyRowV2) -> Vec<String> {
    let mut reasons = Vec::new();
    if is_unclassified(row) {
        reasons.push("unclassified".to_string());
    }
    if row.reverted {
        reasons.push("reverted".to_string());
    }
    if row.intent_confidence == "Medium" || row.intent_confidence == "Low" {
        reasons.push(format!("{} confidence", row.intent_confidence.to_lowercase()));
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
    let head = money.text.trim().split_whitespace().next().unwrap_or("");
    head.replace(['$', ','], "").parse::<f64>().ok()
}

#[must_use]
pub fn build_summary(rows: &[WalletClassifyRowV2]) -> WalletReportSummary {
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
fn category(row: &WalletClassifyRowV2) -> String {
    if row.intent_label.is_empty() {
        row.intent.clone()
    } else {
        row.intent_label.clone()
    }
}

#[must_use]
pub fn review_queue(rows: &[WalletClassifyRowV2]) -> Vec<ReviewRow<'_>> {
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

#[must_use]
pub fn render_csv(rows: &[WalletClassifyRowV2]) -> String {
    let mut out = String::new();
    out.push_str(&CSV_HEADER.iter().map(|h| h.to_string()).collect::<Vec<_>>().join(","));
    out.push('\n');
    for row in rows {
        let fields = vec![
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
        ];
        out.push_str(&csv_row(&fields));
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
    rows: &[WalletClassifyRowV2],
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

<p class="meta" style="margin-top:2rem">Full per-transaction detail is in the accompanying <code>wallet_report.csv</code>.</p>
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

/// Write `wallet_report.csv` and `wallet_report.html` into `dir`, creating the
/// directory if needed. Returns the two written paths `(csv, html)`.
pub fn write_report(
    dir: &Path,
    meta: &ReportMeta,
    rows: &[WalletClassifyRowV2],
    pnl: Option<&PortfolioPnl>,
) -> std::io::Result<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(dir)?;
    let csv_path = dir.join("wallet_report.csv");
    let html_path = dir.join("wallet_report.html");

    let mut csv_file = std::fs::File::create(&csv_path)?;
    csv_file.write_all(render_csv(rows).as_bytes())?;

    let mut html_file = std::fs::File::create(&html_path)?;
    html_file.write_all(render_html(meta, rows, pnl).as_bytes())?;

    Ok((csv_path, html_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::economic::DisplayMoney;

    fn row(intent: &str, label: &str, confidence: &str) -> WalletClassifyRowV2 {
        WalletClassifyRowV2 {
            schema_version: WalletClassifyRowV2::SCHEMA_VERSION,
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
            received_usd: DisplayMoney::amount(&crate::l6_economic::policy::FixedPointAmount {
                value: alloy_primitives::I256::try_from(46_971_000_000i64).unwrap(),
                scale: 8,
            }),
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
    fn csv_has_header_and_one_row_per_tx() {
        let rows = vec![row("Swap", "Swap", "High"), row("UnknownComplexFlow", "Unclassified", "Low")];
        let csv = render_csv(&rows);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3); // header + 2 rows
        assert!(lines[0].starts_with("date,block,tx_hash,category"));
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
            realized_usd: DisplayMoney::amount(&crate::l6_economic::policy::FixedPointAmount {
                value: alloy_primitives::I256::try_from(500_000_000i64).unwrap(),
                scale: 8,
            }),
            unrealized_usd: DisplayMoney::unavailable("no open inventory"),
            realized_disposals: 1,
            note: "test note".into(),
        };
        let html = render_html(&meta, &rows, Some(&pnl));
        assert!(html.contains("Profit &amp; loss"));
        assert!(html.contains("Realized PnL"));
    }
}
