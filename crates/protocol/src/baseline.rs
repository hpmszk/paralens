//! Baselines & deviations — the subscription product.
//!
//! A file-based store of per-key daily metric series (market withdraw flow,
//! exit concentration, failed liquidations, known wallets, vault→market pairs).
//! Each run appends the window's days and tests the *latest* day against the
//! rolling history. Statistical honesty is a hard rule: **no z-score is emitted
//! with fewer than [`MIN_BASELINE_DAYS`] of history** — a deviation is a claim,
//! and a claim needs a baseline.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::markets::MarketRollup;
use crate::report::ProtocolIntelReport;

/// Days of history required before a z-score may be computed.
pub const MIN_BASELINE_DAYS: usize = 5;
/// z at or above which a metric break is high severity.
pub const Z_HIGH: f64 = 3.0;
/// z at or above which it is medium severity.
pub const Z_MEDIUM: f64 = 2.0;
/// Flow at which a first-seen wallet counts as a new whale.
pub const NEW_WHALE_USD: f64 = 1_000_000.0;
/// Daily flow below which a wallet's own flow break is noise, not a signal.
pub const WALLET_FLOW_FLOOR_USD: f64 = 50_000.0;
/// Quiet days after which a tracked wallet counts as dormant.
pub const DORMANT_DAYS: i64 = 14;
/// Single-day flow at which a dormant wallet's return is worth an alert.
pub const REACTIVATION_USD: f64 = 1_000_000.0;
/// Daily market withdraw flow below which a z-break is noise — a $5/day market
/// spiking to $50 is a huge σ and an irrelevant fact.
pub const MARKET_FLOW_FLOOR_USD: f64 = 50_000.0;
/// Priced allocation delta below which a curator's first-entry into a market
/// is not alerted (the pair is still learned). Materiality first: rotation
/// alerts on trivially small flows are a credibility-killer.
pub const ROTATION_MIN_USD: f64 = 100_000.0;
/// Realized bad debt below which no alert fires (still recorded in the
/// series). Dust bad debt is a market mechanic, not a supplier-loss headline.
pub const BAD_DEBT_MIN_USD: f64 = 1_000.0;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricSeries {
    /// date (`YYYY-MM-DD`) → value.
    pub points: BTreeMap<String, f64>,
}

/// The persisted baseline state for one protocol.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BaselineStore {
    #[serde(default)]
    pub version: u32,
    /// Metric series keyed like `market:<id>:withdraw` or `protocol:failed_liqs`.
    #[serde(default)]
    pub series: BTreeMap<String, MetricSeries>,
    /// Wallets already observed in prior windows (for new-whale detection).
    #[serde(default)]
    pub known_wallets: BTreeSet<String>,
    /// `vault:market` allocation pairs already observed (for rotation detection).
    #[serde(default)]
    pub vault_markets: BTreeSet<String>,
    /// Last active date (`YYYY-MM-DD`) per tracked wallet — the dormancy clock
    /// behind `dormant_reactivation`.
    #[serde(default)]
    pub wallet_last_seen: BTreeMap<String, String>,
}

impl BaselineStore {
    #[must_use]
    pub fn new() -> Self {
        Self {
            version: 1,
            ..Self::default()
        }
    }

    pub fn load_json(path: &Path) -> anyhow::Result<Self> {
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }

    pub fn save_json(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn record(&mut self, key: &str, date: &str, value: f64) {
        self.series
            .entry(key.to_string())
            .or_default()
            .points
            .insert(date.to_string(), value);
    }

    /// Rolling mean/σ over the series **excluding** `exclude_date` (the day
    /// under test). `None` until [`MIN_BASELINE_DAYS`] of history exist.
    #[must_use]
    pub fn stats(&self, key: &str, exclude_date: &str) -> Option<(f64, f64, usize)> {
        let series = self.series.get(key)?;
        let values: Vec<f64> = series
            .points
            .iter()
            .filter(|(d, _)| d.as_str() != exclude_date)
            .map(|(_, v)| *v)
            .collect();
        if values.len() < MIN_BASELINE_DAYS {
            return None;
        }
        let n = values.len() as f64;
        let mean = values.iter().sum::<f64>() / n;
        let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
        Some((mean, var.sqrt(), values.len()))
    }
}

/// One detected deviation — the alert payload. `z` is present only when a real
/// baseline existed; absence means the rule fired on an absolute threshold.
#[derive(Debug, Clone, Serialize)]
pub struct Deviation {
    /// `withdrawal_velocity` | `concentration_jump` | `failed_liquidations` |
    /// `new_whale` | `curator_rotation`.
    pub kind: String,
    /// The market id, wallet, or `vault:market` pair the deviation is about.
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    pub observed: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_mean: Option<f64>,
    /// "high" | "medium".
    pub severity: String,
    pub message: String,
}

fn z_severity(z: f64) -> Option<&'static str> {
    if z >= Z_HIGH {
        Some("high")
    } else if z >= Z_MEDIUM {
        Some("medium")
    } else {
        None
    }
}

fn latest_date(markets: &[MarketRollup]) -> Option<String> {
    markets
        .iter()
        .flat_map(|m| m.daily_withdraw.keys())
        .max()
        .cloned()
}

/// Detect deviations for the report's window against `store`, then fold the
/// window into the store (so the next run's baseline includes today). Returns
/// the deviations; the caller persists the updated store.
#[must_use]
pub fn detect_and_update(report: &ProtocolIntelReport, store: &mut BaselineStore) -> Vec<Deviation> {
    let mut out = Vec::new();
    let today = latest_date(&report.markets);

    // ── per-market withdrawal flow + exit concentration ──
    for m in &report.markets {
        let flow_key = format!("market:{}:withdraw", m.market_id);
        let conc_key = format!("market:{}:top3_exit_pct", m.market_id);

        if let Some(today) = &today {
            if let Some(observed) = m.daily_withdraw.get(today) {
                if let Some((mean, sd, _)) = store.stats(&flow_key, today) {
                    if sd > 0.0 && *observed >= MARKET_FLOW_FLOOR_USD {
                        let z = (observed - mean) / sd;
                        if let Some(severity) = z_severity(z) {
                            out.push(Deviation {
                                kind: "withdrawal_velocity".into(),
                                subject: m.market_id.clone(),
                                z: Some(z),
                                observed: *observed,
                                baseline_mean: Some(mean),
                                severity: severity.into(),
                                message: format!(
                                    "{}: withdraw flow {:.0} is {:.1}σ above its {:.0} baseline",
                                    m.label, observed, z, mean
                                ),
                            });
                        }
                    }
                }
            }
            // Concentration jump: today's top-3 exit share vs its history.
            let observed = m.concentration.top3_withdraw_pct;
            if let Some((mean, sd, _)) = store.stats(&conc_key, today) {
                if sd > 0.0 {
                    let z = (observed - mean) / sd;
                    if observed - mean >= 20.0 {
                        if let Some(severity) = z_severity(z) {
                            out.push(Deviation {
                                kind: "concentration_jump".into(),
                                subject: m.market_id.clone(),
                                z: Some(z),
                                observed,
                                baseline_mean: Some(mean),
                                severity: severity.into(),
                                message: format!(
                                    "{}: top-3 exit share {:.0}% vs {:.0}% baseline",
                                    m.label, observed, mean
                                ),
                            });
                        }
                    }
                }
            }
        }

        // Fold this window's days into the store.
        for (date, v) in &m.daily_withdraw {
            store.record(&flow_key, date, *v);
        }
        if let Some(today) = &today {
            store.record(&conc_key, today, m.concentration.top3_withdraw_pct);
        }
    }

    // ── failed liquidations and bad debt (market-specific first) ──
    if let Some(today) = &today {
        for m in &report.liquidations.by_market {
            let failed = m.failed_attempts as f64;
            let failed_key = format!("market:{}:failed_liqs", m.market_id);
            let failed_stats = store.stats(&failed_key, today);
            if failed >= 3.0 {
                let z = failed_stats.and_then(|(mean, sd, _)| (sd > 0.0).then(|| (failed - mean) / sd));
                out.push(Deviation {
                    kind: "failed_liquidations".into(),
                    subject: m.market_id.clone(),
                    z,
                    observed: failed,
                    baseline_mean: failed_stats.map(|(mean, _, _)| mean),
                    severity: "high".into(),
                    message: format!(
                        "{} failed liquidation attempt(s) in market {} — collateral may not be clearing",
                        failed as usize,
                        &m.market_id[..10.min(m.market_id.len())]
                    ),
                });
            }
            store.record(&failed_key, today, failed);

            let bad_debt = m.bad_debt_usd.unwrap_or(0.0);
            let debt_key = format!("market:{}:bad_debt", m.market_id);
            let debt_stats = store.stats(&debt_key, today);
            if bad_debt >= BAD_DEBT_MIN_USD {
                let z = debt_stats.and_then(|(mean, sd, _)| (sd > 0.0).then(|| (bad_debt - mean) / sd));
                out.push(Deviation {
                    kind: "bad_debt_realized".into(),
                    subject: m.market_id.clone(),
                    z,
                    observed: bad_debt,
                    baseline_mean: debt_stats.map(|(mean, _, _)| mean),
                    severity: "high".into(),
                    message: format!(
                        "${bad_debt:.0} bad debt realized in market {}",
                        &m.market_id[..10.min(m.market_id.len())]
                    ),
                });
            }
            store.record(&debt_key, today, bad_debt);
        }
    }

    // ── protocol-level failed liquidations (compatibility summary) ──
    let failed = report.liquidations.failed_attempts as f64;
    if let Some(today) = &today {
        let key = "protocol:failed_liqs";
        let stats = store.stats(key, today);
        if failed >= 3.0 {
            let z = stats.and_then(|(mean, sd, _)| (sd > 0.0).then(|| (failed - mean) / sd));
            out.push(Deviation {
                kind: "failed_liquidations".into(),
                subject: "protocol".into(),
                z,
                observed: failed,
                baseline_mean: stats.map(|(m, _, _)| m),
                severity: "high".into(),
                message: format!("{failed:.0} failed liquidation attempt(s) — collateral may not be clearing"),
            });
        }
        store.record(key, today, failed);
    }

    // ── new whales: first-seen wallets with heavyweight flow ──
    for u in &report.users.top_wallets {
        let Some(flow) = u.flow_usd else { continue };
        if flow >= NEW_WHALE_USD && !store.known_wallets.contains(&u.wallet) {
            out.push(Deviation {
                kind: "new_whale".into(),
                subject: u.wallet.clone(),
                z: None,
                observed: flow,
                baseline_mean: None,
                severity: "medium".into(),
                message: format!(
                    "first-seen wallet {} moved ${:.0} ({})",
                    u.wallet,
                    flow,
                    u.cohort.as_str()
                ),
            });
        }
    }
    for u in &report.users.top_wallets {
        store.known_wallets.insert(u.wallet.clone());
    }

    // ── curator rotation into a market the vault never held before ──
    // Materiality-gated on the *priced* delta: an unpriced or trivially small
    // first-entry is learned (the pair lands in the store) but never alerted.
    for v in &report.vaults {
        for c in &v.allocation_changes {
            let pair = format!("{}:{}", v.vault, c.market_id);
            if c.supplies > 0
                && c.delta_usd.is_some_and(|usd| usd.abs() >= ROTATION_MIN_USD)
                && !store.vault_markets.contains(&pair)
                && !store.vault_markets.is_empty()
            {
                out.push(Deviation {
                    kind: "curator_rotation".into(),
                    subject: pair.clone(),
                    z: None,
                    observed: c.delta_usd.unwrap_or(c.supplies as f64),
                    baseline_mean: None,
                    severity: "medium".into(),
                    message: format!(
                        "{} allocated into a market it never held before ({}…)",
                        v.name,
                        &c.market_id[..10.min(c.market_id.len())]
                    ),
                });
            }
            store.vault_markets.insert(pair);
        }
    }

    out.sort_by(|a, b| a.severity.cmp(&b.severity).then(b.observed.total_cmp(&a.observed)));
    out
}

/// Days since 1970-01-01 for a `YYYY-MM-DD` date (civil-from-days inverse,
/// Howard Hinnant's algorithm). `None` for malformed dates — a dormancy claim
/// is never made on an unparseable clock.
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Detect wallet-level behavior deviations for the report's leaderboard
/// wallets, then fold this window's per-wallet series into the store. Same
/// honesty rules as [`detect_and_update`]: no z without [`MIN_BASELINE_DAYS`]
/// of that wallet's own history, and dormancy needs a stored last-seen date.
#[must_use]
pub fn detect_wallet_deviations(
    report: &ProtocolIntelReport,
    txs: &[crate::activity::ProtocolTx],
    store: &mut BaselineStore,
) -> Vec<Deviation> {
    let mut out = Vec::new();
    let tracked: BTreeMap<&str, &crate::enrich::EnrichedUser> = report
        .users
        .top_wallets
        .iter()
        .map(|u| (u.wallet.as_str(), u))
        .collect();

    // One pass: per-wallet daily (flow, txs).
    let mut daily: BTreeMap<&str, BTreeMap<&str, (f64, usize)>> = BTreeMap::new();
    let mut today: Option<&str> = None;
    for tx in txs {
        if !tracked.contains_key(tx.signer.as_str()) || tx.date.is_empty() {
            continue;
        }
        let d = daily
            .entry(tx.signer.as_str())
            .or_default()
            .entry(tx.date.as_str())
            .or_default();
        d.0 += tx.net_usd.map(f64::abs).unwrap_or(0.0);
        d.1 += 1;
        if today.map_or(true, |t| tx.date.as_str() > t) {
            today = Some(tx.date.as_str());
        }
    }
    let Some(today) = today else { return out };

    for (wallet, days) in &daily {
        let user = tracked[wallet];
        let flow_key = format!("wallet:{wallet}:flow");
        let txs_key = format!("wallet:{wallet}:txs");
        let last_active = days.keys().max().copied().unwrap_or_default();

        // ── flow break: the wallet's own day vs its own history ──
        if let Some((flow_today, _)) = days.get(today) {
            if *flow_today >= WALLET_FLOW_FLOOR_USD {
                if let Some((mean, sd, _)) = store.stats(&flow_key, today) {
                    if sd > 0.0 {
                        let z = (flow_today - mean) / sd;
                        if let Some(severity) = z_severity(z) {
                            out.push(Deviation {
                                kind: "wallet_flow_break".into(),
                                subject: (*wallet).to_string(),
                                z: Some(z),
                                observed: *flow_today,
                                baseline_mean: Some(mean),
                                severity: severity.into(),
                                message: format!(
                                    "{wallet} ({}) moved ${flow_today:.0} — {z:.1}σ above its own ${mean:.0}/day baseline",
                                    user.cohort.as_str()
                                ),
                            });
                        }
                    }
                }
            }

            // ── dormant reactivation: a known quiet wallet returns in size ──
            if *flow_today >= REACTIVATION_USD && store.known_wallets.contains(*wallet) {
                if let Some(last_seen) = store.wallet_last_seen.get(*wallet) {
                    if let (Some(then), Some(now)) = (day_number(last_seen), day_number(today)) {
                        let quiet = now - then;
                        if quiet >= DORMANT_DAYS {
                            out.push(Deviation {
                                kind: "dormant_reactivation".into(),
                                subject: (*wallet).to_string(),
                                z: None,
                                observed: *flow_today,
                                baseline_mean: None,
                                severity: "high".into(),
                                message: format!(
                                    "{wallet} ({}) resumed after {quiet} quiet day(s) with ${flow_today:.0} moved",
                                    user.cohort.as_str()
                                ),
                            });
                        }
                    }
                }
            }
        }

        // ── fold this window into the store ──
        for (date, (flow, tx_count)) in days {
            store.record(&flow_key, date, *flow);
            store.record(&txs_key, date, *tx_count as f64);
        }
        let entry = store.wallet_last_seen.entry((*wallet).to_string()).or_default();
        if last_active > entry.as_str() {
            *entry = last_active.to_string();
        }
    }

    out.sort_by(|a, b| a.severity.cmp(&b.severity).then(b.observed.total_cmp(&a.observed)));
    out
}
