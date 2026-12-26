//! Tiered maintenance margin.
//!
//! Maintenance margin is half the initial margin at a tier's maximum leverage:
//! `rate = 1 / (2 * max_leverage)`. Larger positions fall into tiers with lower
//! maximum leverage. A deduction per tier keeps the requirement continuous at
//! each boundary, so growing a position by one dollar never makes the
//! requirement jump:
//!
//! `maintenance(notional) = notional * rate(tier) - deduction(tier)`

use rust_decimal::Decimal;

/// One tier: from `lower_bound` of notional upwards, at most `max_leverage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier {
    pub lower_bound: Decimal,
    pub max_leverage: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarginTableError {
    #[error("a margin table needs at least one tier")]
    Empty,
    #[error("the first tier must start at zero notional")]
    FirstTierNotZero,
    #[error("tier lower bounds must increase")]
    BoundsNotIncreasing,
    #[error("a tier's maximum leverage must be positive")]
    ZeroLeverage,
}

/// A tier with its rate and deduction worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bracket {
    pub lower: Decimal,
    /// `None` for the last bracket.
    pub upper: Option<Decimal>,
    pub rate: Decimal,
    pub deduction: Decimal,
}

/// The maintenance-margin schedule of one asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarginTable {
    brackets: Vec<Bracket>,
}

impl MarginTable {
    /// # Errors
    /// When the tiers do not describe a schedule starting at zero.
    pub fn new(tiers: &[Tier]) -> Result<Self, MarginTableError> {
        let first = tiers.first().ok_or(MarginTableError::Empty)?;
        if !first.lower_bound.is_zero() {
            return Err(MarginTableError::FirstTierNotZero);
        }
        let mut brackets: Vec<Bracket> = Vec::with_capacity(tiers.len());
        for (index, tier) in tiers.iter().enumerate() {
            if tier.max_leverage == 0 {
                return Err(MarginTableError::ZeroLeverage);
            }
            let rate = Decimal::ONE / Decimal::from(u64::from(tier.max_leverage) * 2);
            let deduction = match brackets.last() {
                None => Decimal::ZERO,
                Some(previous) if tier.lower_bound <= previous.lower => {
                    return Err(MarginTableError::BoundsNotIncreasing);
                }
                Some(previous) => previous.deduction + tier.lower_bound * (rate - previous.rate),
            };
            brackets.push(Bracket {
                lower: tier.lower_bound,
                upper: tiers.get(index + 1).map(|next| next.lower_bound),
                rate,
                deduction,
            });
        }
        Ok(Self { brackets })
    }

    /// One tier: the same maximum leverage at every size.
    ///
    /// # Errors
    /// When `max_leverage` is zero.
    pub fn flat(max_leverage: u32) -> Result<Self, MarginTableError> {
        Self::new(&[Tier {
            lower_bound: Decimal::ZERO,
            max_leverage,
        }])
    }

    /// Maintenance margin for a position of this (absolute) notional value.
    #[must_use]
    pub fn maintenance(&self, notional: Decimal) -> Decimal {
        let bracket = self
            .brackets
            .iter()
            .rev()
            .find(|bracket| notional >= bracket.lower)
            .unwrap_or(&self.brackets[0]);
        notional * bracket.rate - bracket.deduction
    }

    pub(crate) fn brackets(&self) -> &[Bracket] {
        &self.brackets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    /// The schedule Hyperliquid publishes for BTC: 40x up to 150M, then 20x.
    fn btc() -> MarginTable {
        MarginTable::new(&[
            Tier {
                lower_bound: Decimal::ZERO,
                max_leverage: 40,
            },
            Tier {
                lower_bound: dec("150000000"),
                max_leverage: 20,
            },
        ])
        .unwrap()
    }

    #[test]
    fn first_tier_is_half_the_initial_margin() {
        assert_eq!(btc().maintenance(dec("1000000")), dec("12500"));
    }

    #[test]
    fn requirement_is_continuous_at_a_tier_boundary() {
        assert_eq!(btc().maintenance(dec("150000000")), dec("1875000"));
        assert_eq!(btc().maintenance(dec("150000001")), dec("1875000.025"));
    }

    #[test]
    fn malformed_schedules_are_refused() {
        let tier = |lower: &str, max_leverage| Tier {
            lower_bound: dec(lower),
            max_leverage,
        };
        assert_eq!(MarginTable::new(&[]), Err(MarginTableError::Empty));
        assert_eq!(
            MarginTable::new(&[tier("1", 10)]),
            Err(MarginTableError::FirstTierNotZero)
        );
        assert_eq!(
            MarginTable::new(&[tier("0", 10), tier("0", 5)]),
            Err(MarginTableError::BoundsNotIncreasing)
        );
        assert_eq!(MarginTable::flat(0), Err(MarginTableError::ZeroLeverage));
    }
}
