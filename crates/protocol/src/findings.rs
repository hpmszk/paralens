//! Decision-language findings — the institutional headline layer.
//!
//! A finding is a pre-computed *statement a capital allocator acts on*
//! ("92% of withdrawals in IMF/USDS come from one wallet"), derived purely
//! from the already-built report sections. Rules are materiality-guarded so
//! thin markets and near-zero baselines never produce absurd headlines, and
//! every finding carries its `basis` — the numbers and the priced-data caveat
//! it rests on. Nothing here computes new aggregates; it only speaks for them.

use serde::Serialize;

use crate::report::ProtocolIntelReport;

/// Minimum USD-attributed withdraw flow before a market's concentration or
/// velocity is worth a headline. Below this, one small wallet trivially owns
/// the exit side and the statement would be noise.
const MIN_WITHDRAW_USD: f64 = 1_000_000.0;
/// Single-wallet exit dependence threshold (top-1 share of withdraw flow, %).
const TOP1_EXIT_PCT: f64 = 60.0;
/// Flow-concentration thresholds (top-10 share of priced flow, %).
const TOP10_FLOW_MEDIUM_PCT: f64 = 50.0;
const TOP10_FLOW_HIGH_PCT: f64 = 75.0;
/// Velocity guards: the trailing mean must be real money and the spike must be
/// a real day, or ratios explode on near-zero denominators.
const MIN_VELOCITY_TRAILING_USD: f64 = 10_000.0;
const MIN_VELOCITY_LAST_DAY_USD: f64 = 100_000.0;
const MIN_VELOCITY_RATIO: f64 = 3.0;
/// Unique users below which a top-10 concentration share is arithmetic, not a
/// finding — with 12 users, "10 wallets own most of the flow" is a tautology.
const MIN_USERS_FOR_CONCENTRATION: usize = 50;
/// Cap on delivered findings — a headline strip, not a log.
const MAX_FINDINGS: usize = 8;

/// One institutional statement, severity-ranked.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// `flow_concentration` | `exit_dependence` | `failed_liquidations` |
    /// `withdrawal_velocity` | `exit_pressure` | `deviation`.
    pub kind: String,
    /// "high" | "medium" | "info".
    pub severity: String,
    /// The statement itself, in allocator language.
    pub headline: String,
    /// The market id or wallet the statement is about, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The numbers this rests on, including the priced-coverage caveat.
    pub basis: String,
}

fn usd(v: f64) -> String {
    if v.abs() >= 1_000_000.0 {
        format!("${:.1}M", v / 1_000_000.0)
    } else if v.abs() >= 1_000.0 {
        format!("${:.0}K", v / 1_000.0)
    } else {
        format!("${v:.0}")
    }
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

/// USD-attributed withdraw-side flow for a market (Withdraw + WithdrawCollateral).
fn withdraw_usd(m: &crate::markets::MarketRollup) -> f64 {
    ["Withdraw", "WithdrawCollateral"]
        .iter()
        .filter_map(|a| m.actions.get(*a).and_then(|s| s.usd))
        .sum()
}

fn market_label(report: &ProtocolIntelReport, id: &str) -> String {
    report
        .markets
        .iter()
        .find(|m| m.market_id == id)
        .map(|m| m.label.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Build the findings strip from a fully-built report (call after deviations
/// are populated so baseline breaks can be folded in).
#[must_use]
pub fn build_findings(report: &ProtocolIntelReport) -> Vec<Finding> {
    let priced_caveat = format!(
        "{:.1}% of txs priced — statement covers priced flow only",
        report.data_quality.priced_tx_pct
    );
    let mut findings = Vec::new();

    // ── Bad debt: realized supplier loss, not just flow risk ──
    if let Some(m) = report
        .liquidations
        .by_market
        .iter()
        .filter(|m| m.bad_debt_usd.unwrap_or(0.0) >= crate::baseline::BAD_DEBT_MIN_USD)
        .max_by(|a, b| {
            a.bad_debt_usd
                .unwrap_or(0.0)
                .total_cmp(&b.bad_debt_usd.unwrap_or(0.0))
        })
    {
        let bad_debt = m.bad_debt_usd.unwrap_or(0.0);
        findings.push(Finding {
            kind: "bad_debt_realized".into(),
            severity: "high".into(),
            headline: format!(
                "{}: {} bad debt realized and socialized to suppliers",
                market_label(report, &m.market_id),
                usd(bad_debt)
            ),
            subject: Some(m.market_id.clone()),
            basis: format!(
                "{} executed liquidation(s), {} failed attempt(s), {} seized collateral observed. {priced_caveat}.",
                m.liquidations,
                m.failed_attempts,
                m.seized_usd.map(usd).unwrap_or_else(|| "unpriced".into())
            ),
        });
    }

    // ── Flow concentration: how few wallets the protocol's flow runs through ──
    let top10 = report.users.concentration_top10_pct;
    if top10 >= TOP10_FLOW_MEDIUM_PCT && report.users.unique >= MIN_USERS_FOR_CONCENTRATION {
        findings.push(Finding {
            kind: "flow_concentration".into(),
            severity: if top10 >= TOP10_FLOW_HIGH_PCT { "high" } else { "medium" }.into(),
            headline: format!(
                "{top10:.0}% of priced flow moves through 10 wallets \
                 (top wallet alone: {:.0}%)",
                report.users.concentration_top1_pct
            ),
            subject: None,
            basis: format!(
                "{} users observed; top-25 hold {:.0}%. {priced_caveat}.",
                report.users.unique, report.users.concentration_top25_pct
            ),
        });
    }

    // ── Single-wallet exit dependence: markets one wallet can drain ──
    let mut dependent: Vec<&crate::markets::MarketRollup> = report
        .markets
        .iter()
        .filter(|m| {
            m.concentration.top1_withdraw_pct >= TOP1_EXIT_PCT
                && withdraw_usd(m) >= MIN_WITHDRAW_USD
        })
        .collect();
    dependent.sort_by(|a, b| {
        withdraw_usd(b)
            .partial_cmp(&withdraw_usd(a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for m in dependent.iter().take(3) {
        findings.push(Finding {
            kind: "exit_dependence".into(),
            severity: "high".into(),
            headline: format!(
                "{}: {:.0}% of withdrawals come from a single wallet",
                m.label, m.concentration.top1_withdraw_pct
            ),
            subject: Some(m.market_id.clone()),
            basis: format!(
                "{} attributed withdraw flow across {} withdrawing wallet(s); \
                 market trend: {}. {priced_caveat}.",
                usd(withdraw_usd(m)),
                m.concentration.withdrawing_wallets,
                m.trend
            ),
        });
    }

    // ── Failed liquidations: collateral that is not clearing ──
    let l = &report.liquidations;
    if let Some(m) = l.by_market.iter().find(|m| m.failed_cluster) {
        let attempts = m.liquidations + m.failed_attempts;
        let rate = if attempts > 0 {
            100.0 * m.failed_attempts as f64 / attempts as f64
        } else {
            0.0
        };
        findings.push(Finding {
            kind: "failed_liquidations".into(),
            severity: "high".into(),
            headline: format!(
                "{}: {} failed liquidation attempt(s) against {} executed ({rate:.0}% \
                 of attempts revert) — collateral may not be clearing",
                market_label(report, &m.market_id),
                m.failed_attempts,
                m.liquidations
            ),
            subject: Some(m.market_id.clone()),
            basis: format!(
                "Reverted liquidate() calls decoded to this market; {} of {} protocol-level executed \
                 liquidation(s) were embedded in batch transactions.",
                l.batch_embedded, l.total
            ),
        });
    }

    // ── Withdrawal velocity: real-money spikes only ──
    let mut spikes: Vec<&crate::markets::MarketRollup> = report
        .markets
        .iter()
        .filter(|m| {
            m.withdrawal_velocity.as_ref().is_some_and(|v| {
                v.unit.eq_ignore_ascii_case("usd")
                    && v.ratio >= MIN_VELOCITY_RATIO
                    && v.trailing_mean >= MIN_VELOCITY_TRAILING_USD
                    && v.last_day >= MIN_VELOCITY_LAST_DAY_USD
            })
        })
        .collect();
    spikes.sort_by(|a, b| {
        let (va, vb) = (
            a.withdrawal_velocity.as_ref().map(|v| v.last_day).unwrap_or(0.0),
            b.withdrawal_velocity.as_ref().map(|v| v.last_day).unwrap_or(0.0),
        );
        vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(m) = spikes.first() {
        let v = m.withdrawal_velocity.as_ref().expect("filtered above");
        findings.push(Finding {
            kind: "withdrawal_velocity".into(),
            severity: "medium".into(),
            headline: format!(
                "{}: withdrawals ran {:.1}× the in-window norm on the last active day \
                 ({} vs {} trailing mean)",
                m.label,
                v.ratio,
                usd(v.last_day),
                usd(v.trailing_mean)
            ),
            subject: Some(m.market_id.clone()),
            basis: format!(
                "In-window comparison only; baseline-relative z-scores land in \
                 deviations. {priced_caveat}."
            ),
        });
    }

    // ── Exit pressure: material markets only, one summary statement ──
    let material_exit: Vec<&str> = report
        .risk
        .exit_pressure_markets
        .iter()
        .filter_map(|id| {
            report
                .markets
                .iter()
                .find(|m| &m.market_id == id)
                .filter(|m| withdraw_usd(m) >= MIN_WITHDRAW_USD)
                .map(|m| m.label.as_str())
        })
        .collect();
    if !material_exit.is_empty() {
        let shown = material_exit.iter().take(3).copied().collect::<Vec<_>>().join(", ");
        findings.push(Finding {
            kind: "exit_pressure".into(),
            severity: "medium".into(),
            headline: format!(
                "{} market(s) with ≥$1M exit flow are cooling with a top-3-concentrated \
                 exit — {shown}{}",
                material_exit.len(),
                if material_exit.len() > 3 { ", …" } else { "" }
            ),
            subject: None,
            basis: format!(
                "Exit pressure = cooling trend + top-3 withdrawers ≥50% of exit flow; \
                 {} flagged market(s) below the $1M materiality bar are omitted here. \
                 {priced_caveat}.",
                report.risk.exit_pressure_markets.len() - material_exit.len()
            ),
        });
    }

    // ── Wallet behavior break: a tracked wallet acting out of character ──
    // Dormant reactivations outrank flow breaks (rarer, more actionable).
    if let Some(d) = report
        .deviations
        .iter()
        .filter(|d| d.kind == "dormant_reactivation" || d.kind == "wallet_flow_break")
        .max_by(|a, b| {
            let rank = |d: &crate::baseline::Deviation| {
                (
                    (d.kind == "dormant_reactivation") as u8,
                    (d.severity == "high") as u8,
                    d.observed,
                )
            };
            rank(a).partial_cmp(&rank(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
    {
        findings.push(Finding {
            kind: "wallet_behavior".into(),
            severity: d.severity.clone(),
            headline: d.message.clone(),
            subject: Some(d.subject.clone()),
            basis: format!(
                "{}. {priced_caveat}.",
                d.z.map(|z| format!(
                    "Break at {z:.1}σ vs this wallet's own rolling baseline"
                ))
                .unwrap_or_else(|| "Absolute rule: known wallet, ≥14 quiet days, ≥$1M day".into())
            ),
        });
    }

    // ── Top baseline deviation, deduped against rule-covered kinds ──
    if let Some(d) = report
        .deviations
        .iter()
        .filter(|d| {
            d.severity == "high"
                && d.kind != "failed_liquidations"
                && d.kind != "wallet_flow_break"
                && d.kind != "dormant_reactivation"
        })
        .max_by(|a, b| {
            a.z.unwrap_or(0.0)
                .partial_cmp(&b.z.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    {
        findings.push(Finding {
            kind: "deviation".into(),
            severity: "high".into(),
            headline: d.message.clone(),
            subject: Some(d.subject.clone()),
            basis: format!(
                "Baseline-relative{}; observed {:.0}{}.",
                d.z.map(|z| format!(" break at {z:.1}σ")).unwrap_or_default(),
                d.observed,
                d.baseline_mean
                    .map(|m| format!(" vs {m:.0} rolling mean"))
                    .unwrap_or_default()
            ),
        });
    }

    findings.sort_by_key(|f| severity_rank(&f.severity));
    findings.truncate(MAX_FINDINGS);
    findings
}
