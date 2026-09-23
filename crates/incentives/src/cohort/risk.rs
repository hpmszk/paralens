//! What risk the incentive's capital structure carries.
//!
//! This is a *description of a cohort's balance sheets*, not a prediction. It
//! says how much of a program's rewarded capital sits close to its liquidation
//! boundary; it does not say that boundary will be crossed, and nothing here
//! models price.
//!
//! The reason it is worth reporting at all is that the figure is invisible in
//! every number a sponsor currently sees. A campaign's TVL, APR and recipient
//! count are all identical whether its capital sits at a health factor of 3 or
//! of 1.02 — and in the second case a small move in one asset liquidates the
//! program's entire cohort at once.

use rust_decimal::Decimal;

use crate::economics::equity::AccountState;

/// Default health-factor threshold for "thin".
///
/// 1.05 is not a claim about where liquidation happens — that is exactly 1.0 —
/// but a band close enough to it that a small adverse move reaches it. The
/// measured flagship cohort sat at 1.02–1.03, comfortably inside this.
pub const THIN_HEALTH_FACTOR: &str = "1.05";

/// Health-factor distribution across a rewarded cohort, weighted by reward.
///
/// Reward-weighting is the point. An unweighted count answers "how many
/// addresses are thin", which a long tail of dust positions can dominate in
/// either direction. Weighting by reward answers "how much of what this program
/// paid for is thin", which is the sponsor's question.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RiskConcentration {
    /// Threshold used, as a decimal string.
    pub threshold: String,
    /// Recipients with a health factor at all. Never assumed to be the cohort:
    /// an address with no debt, behind a forwarder, or on a protocol without
    /// the concept reports none.
    pub measured: usize,
    /// Of those, how many sit below the threshold.
    pub thin: usize,
    /// Share of *measured* reward weight sitting below the threshold.
    pub thin_reward_share: String,
    /// Lowest health factor observed.
    pub min_health_factor: Option<String>,
    /// Median health factor across measured recipients.
    pub median_health_factor: Option<String>,
}

/// One cohort member's risk input.
#[derive(Debug, Clone)]
pub struct RiskInput<'a> {
    pub state: Option<&'a AccountState>,
    /// This recipient's share of the campaign's rewards.
    pub reward_share: Decimal,
}

/// Summarize health-factor risk across a cohort.
///
/// Returns `None` when no recipient reported a health factor — that is an
/// absence of measurement, and emitting zeros would read as a cohort with no
/// risk rather than a cohort nobody measured.
#[must_use]
pub fn risk_concentration(
    inputs: &[RiskInput<'_>],
    threshold: Decimal,
) -> Option<RiskConcentration> {
    let mut factors: Vec<(Decimal, Decimal)> = inputs
        .iter()
        .filter_map(|input| {
            let factor = input.state?.health_factor?;
            Some((factor, input.reward_share.max(Decimal::ZERO)))
        })
        .collect();
    if factors.is_empty() {
        return None;
    }

    factors.sort_by_key(|(factor, _)| *factor);

    let measured_weight: Decimal = factors.iter().map(|(_, weight)| *weight).sum();
    let thin_weight: Decimal = factors
        .iter()
        .filter(|(factor, _)| *factor < threshold)
        .map(|(_, weight)| *weight)
        .sum();
    let thin = factors.iter().filter(|(f, _)| *f < threshold).count();

    // Share of the *measured* weight, not of the whole campaign: the caller
    // reports coverage separately, and silently dividing by the full reward
    // total would understate the risk among the addresses actually read.
    let thin_reward_share = if measured_weight > Decimal::ZERO {
        thin_weight
            .checked_div(measured_weight)
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };

    let median = median_of(&factors);

    Some(RiskConcentration {
        threshold: threshold.normalize().to_string(),
        measured: factors.len(),
        thin,
        thin_reward_share: thin_reward_share.round_dp(6).normalize().to_string(),
        min_health_factor: factors
            .first()
            .map(|(factor, _)| factor.round_dp(4).normalize().to_string()),
        median_health_factor: median.map(|m| m.round_dp(4).normalize().to_string()),
    })
}

/// Median of an ascending list. Even counts take the lower of the two middles
/// rather than averaging, so the reported value is one an address actually had.
fn median_of(sorted: &[(Decimal, Decimal)]) -> Option<Decimal> {
    if sorted.is_empty() {
        return None;
    }
    Some(sorted[(sorted.len() - 1) / 2].0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economics::equity::AccountScope;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).expect("decimal")
    }

    fn state(factor: Option<&str>) -> AccountState {
        AccountState {
            address: "0xabc".into(),
            chain_id: 1,
            block: 1,
            scope: AccountScope::WholeAccount,
            gross: Decimal::from(100),
            debt: Decimal::from(90),
            health_factor: factor.map(dec),
            denomination: crate::economics::equity::Denomination::Usd,
        }
    }

    fn threshold() -> Decimal {
        dec(THIN_HEALTH_FACTOR)
    }

    #[test]
    fn a_cohort_nobody_measured_is_none_not_zero_risk() {
        let none = state(None);
        let inputs = vec![
            RiskInput {
                state: Some(&none),
                reward_share: dec("0.5"),
            },
            RiskInput {
                state: None,
                reward_share: dec("0.5"),
            },
        ];
        assert!(risk_concentration(&inputs, threshold()).is_none());
    }

    #[test]
    fn the_measured_flagship_cohort_reads_as_entirely_thin() {
        // Seven positions at 1.02-1.03 against a 1.05 threshold.
        let states: Vec<AccountState> = ["1.02", "1.02", "1.03", "1.02", "1.03", "1.02", "1.03"]
            .iter()
            .map(|f| state(Some(f)))
            .collect();
        let inputs: Vec<RiskInput<'_>> = states
            .iter()
            .map(|s| RiskInput {
                state: Some(s),
                reward_share: dec("0.1"),
            })
            .collect();

        let r = risk_concentration(&inputs, threshold()).expect("some");
        assert_eq!(r.measured, 7);
        assert_eq!(r.thin, 7);
        assert_eq!(r.thin_reward_share, "1");
        assert_eq!(r.min_health_factor.as_deref(), Some("1.02"));
    }

    #[test]
    fn reward_weighting_is_what_makes_the_figure_meaningful() {
        // Nine dust positions that are safe, one dominant position that is not.
        // An unweighted count calls this cohort 10% thin; weighted by what the
        // program actually paid, it is 90% thin.
        let thin = state(Some("1.01"));
        let safe = state(Some("3.0"));
        let mut inputs = vec![RiskInput {
            state: Some(&thin),
            reward_share: dec("0.9"),
        }];
        for _ in 0..9 {
            inputs.push(RiskInput {
                state: Some(&safe),
                reward_share: dec("0.011111"),
            });
        }

        let r = risk_concentration(&inputs, threshold()).expect("some");
        assert_eq!(r.thin, 1, "one address");
        assert!(
            r.thin_reward_share.starts_with("0.9"),
            "but 90% of the spend: {}",
            r.thin_reward_share
        );
    }

    #[test]
    fn an_unmeasured_recipient_does_not_dilute_the_measured_share() {
        // Dividing by the full campaign weight would report 45% here and read
        // as "mostly fine" when every address actually read was thin.
        let thin = state(Some("1.01"));
        let inputs = vec![
            RiskInput {
                state: Some(&thin),
                reward_share: dec("0.45"),
            },
            RiskInput {
                state: None,
                reward_share: dec("0.55"),
            },
        ];
        let r = risk_concentration(&inputs, threshold()).expect("some");
        assert_eq!(r.measured, 1);
        assert_eq!(r.thin_reward_share, "1");
    }

    #[test]
    fn a_safe_cohort_reports_zero_thin_share_not_none() {
        let safe = state(Some("2.5"));
        let inputs = vec![RiskInput {
            state: Some(&safe),
            reward_share: dec("1"),
        }];
        let r = risk_concentration(&inputs, threshold()).expect("some");
        assert_eq!(r.thin, 0);
        assert_eq!(r.thin_reward_share, "0");
    }

    #[test]
    fn the_median_is_a_value_some_address_actually_had() {
        let states: Vec<AccountState> = ["1.0", "2.0", "3.0", "4.0"]
            .iter()
            .map(|f| state(Some(f)))
            .collect();
        let inputs: Vec<RiskInput<'_>> = states
            .iter()
            .map(|s| RiskInput {
                state: Some(s),
                reward_share: dec("0.25"),
            })
            .collect();
        let r = risk_concentration(&inputs, threshold()).expect("some");
        assert_eq!(
            r.median_health_factor.as_deref(),
            Some("2"),
            "the lower middle, not an averaged 2.5 nobody held"
        );
    }
}
