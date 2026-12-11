//! Global invariants, checked on every campaign fixture.
//!
//! These are the "a fix can never silently break what worked" backbone, and they
//! are non-negotiable: they run before the per-fixture expectation check and
//! before the `pending` branch, so a known-gap fixture may classify differently
//! but may never violate one of these.
//!
//! Enforced here: I1, I2, I4, I6, I7, I8, I9. I3 (position series monotonicity)
//! and I5 (the event-reconstruction anchor) require a position series, which
//! derive mode does not build; they arrive with verify mode. Extend this file as
//! the crate tightens — never loosen a check to make a fixture pass.

use rust_decimal::Decimal;

use paralens_incentives::merkl::model::u256_to_decimal_scaled;
use paralens_incentives::report::artifact::CampaignReport;

use crate::common::FixtureBundle;
use paralens_incentives::seal::Sealed;

/// Tolerance for share-sum equality. Shares are exact decimals, but each is a
/// division, so the sum carries at most rounding at the last place.
const SHARE_EPSILON: &str = "0.000000000001";

/// Assert every enforced invariant for one run. Panics listing every violation,
/// not just the first.
pub fn assert_invariants(report: &CampaignReport, bundle: &FixtureBundle, label: &str) {
    let mut violations: Vec<String> = Vec::new();

    check_shares_sum_to_one(report, &mut violations); // I1
    check_recipient_coverage(report, &mut violations); // I2
    check_capital_within_gross(report, &mut violations); // I4
    check_hash_is_reproducible(report, &mut violations); // I6
    check_rewards_within_budget(report, bundle, &mut violations); // I7
    check_metrics_carry_lineage(report, &mut violations); // I8
    check_cohort_sections_are_well_formed(report, &mut violations); // I9

    assert!(
        violations.is_empty(),
        "[{label}] invariant violations:\n  - {}",
        violations.join("\n  - ")
    );
}

/// I1: derived reward shares sum to 1.
fn check_shares_sum_to_one(report: &CampaignReport, violations: &mut Vec<String>) {
    if report.recipients.is_empty() {
        return;
    }
    let epsilon = Decimal::from_str_exact(SHARE_EPSILON).expect("epsilon");
    let mut total = Decimal::ZERO;
    for row in &report.recipients {
        match Decimal::from_str_exact(&row.reward_share) {
            Ok(share) => {
                if share < Decimal::ZERO {
                    violations.push(format!(
                        "I1: recipient {} has a negative share {}",
                        row.address, row.reward_share
                    ));
                }
                total += share;
            }
            Err(_) => violations.push(format!(
                "I1: recipient {} has an unparseable share {}",
                row.address, row.reward_share
            )),
        }
    }
    if (total - Decimal::ONE).abs() > epsilon {
        violations.push(format!("I1: shares sum to {total}, expected 1"));
    }
}

/// I2: coverage counts describe the reported recipient set.
fn check_recipient_coverage(report: &CampaignReport, violations: &mut Vec<String>) {
    let coverage = &report.coverage;
    if coverage.recipients_total != report.recipients.len() {
        violations.push(format!(
            "I2: coverage claims {} recipients but {} rows were emitted",
            coverage.recipients_total,
            report.recipients.len()
        ));
    }
    if coverage.recipients_measured > coverage.recipients_total {
        violations.push(format!(
            "I2: {} measured exceeds {} total",
            coverage.recipients_measured, coverage.recipients_total
        ));
    }
    let measured_rows = report
        .recipients
        .iter()
        .filter(|row| row.independent_capital.is_some())
        .count();
    if measured_rows != coverage.recipients_measured {
        violations.push(format!(
            "I2: coverage claims {} measured but {measured_rows} rows carry capital",
            coverage.recipients_measured
        ));
    }
}

/// I4: independent capital never exceeds the campaign gross it is attributed
/// from. True by construction under the equity-ratio formulation; checked so a
/// future change to that formula cannot break it silently.
fn check_capital_within_gross(report: &CampaignReport, violations: &mut Vec<String>) {
    for row in &report.recipients {
        let (Some(gross), Some(capital)) = (&row.campaign_gross, &row.independent_capital) else {
            continue;
        };
        let (Some(gross), Some(capital)) = (gross.decimal(), capital.decimal()) else {
            violations.push(format!(
                "I4: recipient {} has unparseable gross or capital",
                row.address
            ));
            continue;
        };
        if capital > gross {
            violations.push(format!(
                "I4: recipient {} capital {capital} exceeds gross {gross}",
                row.address
            ));
        }
        if capital < Decimal::ZERO {
            violations.push(format!(
                "I4: recipient {} has negative capital {capital}",
                row.address
            ));
        }
    }
}

/// I6: the sealed artifact hashes to its recorded output hash.
fn check_hash_is_reproducible(report: &CampaignReport, violations: &mut Vec<String>) {
    match report.verify_hash() {
        Ok(true) => {}
        Ok(false) => violations.push(format!(
            "I6: report does not hash to its recorded output_hash {}",
            report.output_hash
        )),
        Err(error) => violations.push(format!("I6: report is not canonicalizable: {error}")),
    }
}

/// I7: total rewards never exceed the campaign budget, and the recipient list
/// is complete.
///
/// This is the backstop for pagination truncation: a truncated list still
/// normalizes to 1 under I1, so only a budget cross-check can catch it.
fn check_rewards_within_budget(
    report: &CampaignReport,
    bundle: &FixtureBundle,
    violations: &mut Vec<String>,
) {
    let decimals = bundle
        .merkl
        .campaign
        .reward_token
        .as_ref()
        .map_or(18, |token| token.decimals);
    let Some(budget) = u256_to_decimal_scaled(bundle.merkl.campaign.amount, decimals) else {
        return;
    };
    let total: Decimal = bundle
        .merkl
        .rewards
        .rows
        .iter()
        .filter_map(|row| u256_to_decimal_scaled(row.amount, decimals))
        .sum();
    if total > budget {
        violations.push(format!(
            "I7: rewards total {total} exceed the campaign budget {budget}"
        ));
    }
    if !bundle.merkl.rewards.complete {
        let flagged = report.refusals.iter().any(|refusal| {
            matches!(
                refusal.reason,
                paralens_incentives::refusal::RefusalReason::RewardSetIncomplete
            )
        });
        if !flagged {
            violations.push(
                "I7: reward set is incomplete but no RewardSetIncomplete refusal was emitted"
                    .to_string(),
            );
        }
    }
}

/// I8: every emitted metric carries provenance, and a metric derived by
/// trusting Merkl is never presented as verification of Merkl.
fn check_metrics_carry_lineage(report: &CampaignReport, violations: &mut Vec<String>) {
    for (name, metric) in &report.metrics {
        if metric.lineage.is_empty() {
            violations.push(format!("I8: metric `{name}` carries no lineage"));
        }
    }
    for row in &report.recipients {
        for (label, metric) in [
            ("campaign_gross", &row.campaign_gross),
            ("independent_capital", &row.independent_capital),
        ] {
            if let Some(metric) = metric {
                if metric.lineage.is_empty() {
                    violations.push(format!(
                        "I8: {} on recipient {} carries no lineage",
                        label, row.address
                    ));
                }
            }
        }
    }
}

/// I9: cohort sections are shares, and a section that exists was measured.
///
/// Concentration and risk are the first figures in this crate that summarize a
/// *population* rather than one recipient, and both have a failure mode the
/// per-recipient invariants cannot catch: emitting a zero where nothing was
/// measured. `None` and `0` must stay distinguishable, because "no recipient
/// reported a health factor" and "no recipient is near liquidation" are
/// opposite findings that would otherwise render identically.
fn check_cohort_sections_are_well_formed(report: &CampaignReport, violations: &mut Vec<String>) {
    let one = Decimal::ONE;
    let parse = |label: &str, raw: &str, violations: &mut Vec<String>| -> Option<Decimal> {
        match Decimal::from_str_exact(raw) {
            Ok(value) => Some(value),
            Err(_) => {
                violations.push(format!("I9: {label} is not a decimal: {raw}"));
                None
            }
        }
    };

    if let Some(c) = &report.concentration {
        if c.recipients == 0 {
            violations.push("I9: concentration reported over zero recipients".to_string());
        }
        if c.top_n > c.recipients {
            violations.push(format!(
                "I9: top_n {} exceeds recipient count {}",
                c.top_n, c.recipients
            ));
        }
        if c.recipients_to_half == 0 || c.recipients_to_half > c.recipients {
            violations.push(format!(
                "I9: recipients_to_half {} outside 1..={}",
                c.recipients_to_half, c.recipients
            ));
        }
        for (label, raw) in [("top_n_share", &c.top_n_share), ("hhi", &c.hhi)] {
            if let Some(value) = parse(label, raw, violations) {
                if value < Decimal::ZERO || value > one {
                    violations.push(format!("I9: {label} outside [0,1]: {value}"));
                }
            }
        }
        // A single recipient is total concentration; the HHI cannot be below
        // 1/n for any distribution, which catches a mis-normalized sum.
        if let Some(hhi) = Decimal::from_str_exact(&c.hhi).ok() {
            if let Some(floor) = one.checked_div(Decimal::from(c.recipients as u64)) {
                // Rounding is at the 6th place; allow exactly that much slack.
                let epsilon = Decimal::from_str_exact("0.000001").unwrap_or(Decimal::ZERO);
                if hhi + epsilon < floor {
                    violations.push(format!(
                        "I9: hhi {hhi} below the 1/n floor {floor} for {} recipients",
                        c.recipients
                    ));
                }
            }
        }
    }

    if let Some(r) = &report.risk {
        if r.measured == 0 {
            violations.push(
                "I9: risk section present with zero measured recipients — absence of \
                 measurement must be None, not a zeroed section"
                    .to_string(),
            );
        }
        if r.thin > r.measured {
            violations.push(format!(
                "I9: thin {} exceeds measured {}",
                r.thin, r.measured
            ));
        }
        if let Some(value) = parse("thin_reward_share", &r.thin_reward_share, violations) {
            if value < Decimal::ZERO || value > one {
                violations.push(format!("I9: thin_reward_share outside [0,1]: {value}"));
            }
        }
        // A thin count of zero and a thin share above zero contradict.
        let share_positive = Decimal::from_str_exact(&r.thin_reward_share)
            .map(|v| v > Decimal::ZERO)
            .unwrap_or(false);
        if (r.thin == 0) != !share_positive {
            violations.push(format!(
                "I9: thin count {} disagrees with thin_reward_share {}",
                r.thin, r.thin_reward_share
            ));
        }
        if r.measured > report.recipients.len() {
            violations.push(format!(
                "I9: risk measured {} exceeds the {} recipients in the report",
                r.measured,
                report.recipients.len()
            ));
        }
    }
}
