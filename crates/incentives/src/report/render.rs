//! Human-readable rendering of a run.
//!
//! Every bounded number prints its direction, and the account scope is stated
//! rather than implied — a leverage figure read account-wide is a property of
//! the address, not of the campaign position, and a reader must not have to
//! guess which.

use std::fmt::Write as _;

use crate::economics::equity::AccountScope;
use crate::report::artifact::{CampaignReport, MetricRow};
use crate::trust::Bound;

fn bound_suffix(bound: Bound) -> &'static str {
    match bound {
        Bound::Exact => "",
        Bound::Upper => "   (upper bound)",
        Bound::Lower => "   (lower bound)",
        Bound::Unknown => "   (bound: unknown)",
    }
}

/// Round for display only. The artifact keeps full precision; a terminal does
/// not need thirty significant figures to convey a number.
fn short(value: &str, places: u32) -> String {
    rust_decimal::Decimal::from_str_exact(value).map_or_else(
        |_| value.to_string(),
        |d| d.round_dp(places).normalize().to_string(),
    )
}

fn metric_line(label: &str, metric: Option<&MetricRow>) -> String {
    match metric {
        Some(metric) => format!(
            "  {label:<22}{}{}\n",
            short(&metric.value, 4),
            bound_suffix(metric.bound)
        ),
        None => format!("  {label:<22}—\n"),
    }
}

/// Render a report as plain text for a terminal.
#[must_use]
pub fn render(report: &CampaignReport) -> String {
    let mut out = String::new();
    let campaign = &report.campaign;

    let _ = writeln!(
        out,
        "{}  [chain {}]",
        campaign.name, report.pins.compute_chain_id
    );
    let _ = writeln!(out, "  campaign             {}", campaign.campaign_id);
    let _ = writeln!(
        out,
        "  window               {} → {}  ({:?})",
        report.pins.window.start, report.pins.window.end, campaign.finality
    );
    let _ = writeln!(
        out,
        "  advertised APR       {}%   (native {}%)",
        campaign
            .advertised_apr
            .as_deref()
            .map_or_else(|| "—".to_string(), |v| short(v, 4)),
        campaign
            .native_apr
            .as_deref()
            .map_or_else(|| "—".to_string(), |v| short(v, 4))
    );

    let _ = writeln!(out);
    out.push_str(&metric_line(
        "TWA TVL (USD)",
        report.metrics.get("twa_tvl_usd"),
    ));
    out.push_str(&metric_line(
        "annualized spend",
        report.metrics.get("annualized_spend_usd"),
    ));
    out.push_str(&metric_line(
        "independent capital",
        report.metrics.get("independent_capital_usd"),
    ));
    out.push_str(&metric_line(
        "effective cost",
        report.metrics.get("effective_cost_of_capital"),
    ));

    let _ = writeln!(out);
    let scope = match report.coverage.scope {
        AccountScope::WholeAccount => "account-wide",
        AccountScope::CampaignVenue => "campaign venue",
    };
    let _ = writeln!(
        out,
        "  recipients           {} total, {} measured ({} of rewards, {scope} reads)",
        report.coverage.recipients_total,
        report.coverage.recipients_measured,
        report.coverage.reward_share_measured
    );

    if let Some(c) = &report.concentration {
        let _ = writeln!(
            out,
            "  concentration        top-{} hold {} of rewards · HHI {} · {} address(es) are \
             half the program",
            c.top_n, c.top_n_share, c.hhi, c.recipients_to_half
        );
    }
    if let Some(r) = &report.risk {
        let _ = writeln!(
            out,
            "  health factors       {} of {} measured below {} · {} of measured reward \
             weight · min {}",
            r.thin,
            r.measured,
            r.threshold,
            r.thin_reward_share,
            r.min_health_factor.as_deref().unwrap_or("n/a")
        );
        let _ = writeln!(
            out,
            "  note                 health factors describe the cohort's balance sheets; \
             they are not a prediction"
        );
    } else {
        // Absence must be visible: a missing line reads as "no risk" to anyone
        // scanning, which is the opposite of "nobody measured".
        let _ = writeln!(
            out,
            "  health factors       not measured (no chain reads reported one)"
        );
    }

    if campaign.eligibility_gated {
        let _ = writeln!(
            out,
            "  note                 eligibility is gated on chain state, so gross is \
             eligible-gross and understates the true position"
        );
    }
    if campaign.forwarding_enabled {
        let _ = writeln!(
            out,
            "  note                 rewards may be forwarded through vaults; recipients \
             need not hold the asset directly"
        );
    }

    let _ = writeln!(out);
    if report.refusals.is_empty() {
        let _ = writeln!(out, "  refusals             none");
    } else {
        let _ = writeln!(out, "  refusals             {}", report.refusals.len());
        for refusal in &report.refusals {
            let _ = writeln!(out, "    - {}", refusal.display_line());
        }
    }

    let top: Vec<_> = report.recipients.iter().take(10).collect();
    if !top.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "  {:<44}{:>10}  {:>18}  {:>10}",
            "recipient", "share", "account gross", "leverage"
        );
        let mut sorted = report.recipients.clone();
        sorted.sort_by(|left, right| {
            right
                .reward_share
                .parse::<f64>()
                .unwrap_or(0.0)
                .partial_cmp(&left.reward_share.parse::<f64>().unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for row in sorted.iter().take(10) {
            let _ = writeln!(
                out,
                "  {:<44}{:>10}  {:>18}  {:>10}",
                row.address,
                short(&row.reward_share, 6),
                row.account_gross
                    .as_deref()
                    .map_or_else(|| "—".to_string(), |v| short(v, 0)),
                row.leverage
                    .as_deref()
                    .map_or_else(|| "—".to_string(), |v| short(v, 2))
            );
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "  run_id               {}", report.run_id);
    let _ = writeln!(out, "  output_hash          {}", report.output_hash);
    if report.trusts_merkl() {
        let _ = writeln!(
            out,
            "  lineage              derive mode — Merkl's reward shares were trusted, \
             not verified"
        );
    }
    out
}
