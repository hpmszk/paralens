//! Wallet activity summary + review queue over classified rows.
//!
//! This module is a pure projection over already-classified
//! [`WalletClassifyRowV4`] rows — it performs no RPC and no classification.
//! Human-facing renderings (CSV/HTML/Markdown/LLM prompt) were removed in the
//! TIE strip (Phase A5); only the typed intel JSON is emitted.

mod wallet_intel;

pub use paralens::presentation::labels::{intent_label, motif_label, protocol_label};
pub use wallet_intel::{
    build_wallet_intel, render_intel_json, WalletIntelReport, WalletReportPaths,
};

use std::collections::BTreeMap;
use std::path::Path;

use paralens::presentation::economic::DisplayMoney;
use crate::presentation::intel_row::WalletClassifyRowV4;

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
    let head = money.text.trim().split_whitespace().next().unwrap_or("");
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
// HTML
// ---------------------------------------------------------------------------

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
/// Write the wallet bundle. Only the typed intel JSON survives the TIE strip —
/// the CSV/HTML/Markdown/LLM-prompt artifacts were human-facing renderings and
/// are gone (Phase A5).
pub fn write_report(
    dir: &Path,
    meta: &ReportMeta,
    rows: &[WalletClassifyRowV4],
) -> std::io::Result<WalletReportPaths> {
    std::fs::create_dir_all(dir)?;
    let intel_json_path = dir.join("wallet_intel.json");
    let intel = build_wallet_intel(meta, rows);
    std::fs::write(&intel_json_path, render_intel_json(&intel))?;
    Ok(WalletReportPaths {
        intel_json: intel_json_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paralens::presentation::economic::DisplayMoney;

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
            received_usd: DisplayMoney::amount(&paralens::l6_economic::policy::FixedPointAmount {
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
            tx_selector: String::new(),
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
}
