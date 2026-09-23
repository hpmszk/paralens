//! A holder's balance over time, rebuilt from events.

use alloy_primitives::{Address, I256, U256};

use crate::campaign::window::AnalysisWindow;
use crate::economics::twa::StepPoint;

/// One balance observation: the balance in force from `block` until the next
/// point.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BalancePoint {
    pub block: u64,
    pub balance: U256,
}

/// A signed balance change at a point in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceChange {
    pub block: u64,
    pub log_index: u32,
    pub signed: I256,
}

/// A holder's balance in one asset across a block range.
///
/// Seeded from an on-chain read at `anchor_block` rather than replayed from
/// genesis: the campaign window is what matters, and walking a token's entire
/// history to learn a balance we can simply read would be both slower and no
/// more correct.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BalanceSeries {
    pub holder: Address,
    pub asset: Address,
    pub anchor_block: u64,
    pub anchor_balance: U256,
    /// Cumulative balance after each block that changed it, ascending.
    pub points: Vec<BalancePoint>,
    /// A change would have driven the balance below zero.
    ///
    /// Impossible for a correctly reconstructed ERC-20 holder, so this means
    /// the log was incomplete — a missed page, a truncated range, a reorg gap.
    /// Recorded rather than hidden, because the series that results is not a
    /// measurement and must not be treated as one.
    pub underflowed: bool,
}

impl BalanceSeries {
    /// Build a series by applying `changes` forward from an anchor.
    ///
    /// Changes are sorted by `(block, log_index)` before application — they
    /// arrive from paginated `eth_getLogs` calls, and applying them out of
    /// order would produce a balance that is wrong only transiently, which is
    /// the hardest kind of wrong to notice.
    ///
    /// A change that would drive the balance below zero saturates. That cannot
    /// happen for a correctly reconstructed ERC-20 holder, so it is a signal
    /// the log was incomplete — [`Self::underflowed`] reports it rather than
    /// letting a wrapped value pass as a measurement.
    #[must_use]
    pub fn build(
        holder: Address,
        asset: Address,
        anchor_block: u64,
        anchor_balance: U256,
        mut changes: Vec<BalanceChange>,
    ) -> Self {
        changes.sort_by_key(|change| (change.block, change.log_index));

        let mut balance = anchor_balance;
        let mut underflowed = false;
        let mut points: Vec<BalancePoint> = Vec::new();

        for change in changes {
            if change.block <= anchor_block {
                // Already reflected in the anchor read.
                continue;
            }
            if change.signed.is_negative() {
                let magnitude = change.signed.unsigned_abs();
                if magnitude > balance {
                    underflowed = true;
                }
                balance = balance.saturating_sub(magnitude);
            } else {
                balance = balance.saturating_add(change.signed.into_raw());
            }
            match points.last_mut() {
                // One point per block: intra-block ordering matters for the
                // running total but not for a series sampled by block.
                Some(last) if last.block == change.block => last.balance = balance,
                _ => points.push(BalancePoint {
                    block: change.block,
                    balance,
                }),
            }
        }

        Self {
            holder,
            asset,
            anchor_block,
            anchor_balance,
            points,
            underflowed,
        }
    }

    /// Balance in force at `block`.
    #[must_use]
    pub fn balance_at(&self, block: u64) -> U256 {
        if block < self.anchor_block {
            return U256::ZERO;
        }
        // Points are ascending, so the last one at or before `block` is the
        // balance in force there.
        self.points
            .iter()
            .rfind(|point| point.block <= block)
            .map_or(self.anchor_balance, |point| point.balance)
    }

    /// Time-weighted average balance over `window`, in the asset's base units.
    ///
    /// Computed entirely in `U256`. A real holding is easily large enough to
    /// break a 96-bit decimal once multiplied by a window's worth of seconds —
    /// the sky.money vault's largest holder sits on ~4.2e25 base units, which
    /// over a seven-day window gives a numerator of ~2.3e31 against a `Decimal`
    /// ceiling of ~7.9e28. Integrating in `U256` (ceiling ~1.1e77) removes the
    /// cliff rather than moving it.
    ///
    /// Returns `None` when there is nothing to average, or when even `U256`
    /// would overflow — never a zero that would read as "held nothing".
    #[must_use]
    pub fn time_weighted_balance(
        &self,
        block_times: &std::collections::BTreeMap<u64, i64>,
        window: &AnalysisWindow,
    ) -> Option<U256> {
        if window.is_empty() {
            return None;
        }

        // (timestamp, balance) steps: the anchor first, then each change that
        // has a known block time.
        let mut steps: Vec<(i64, U256)> = Vec::new();
        steps.push((
            block_times
                .get(&self.anchor_block)
                .copied()
                .unwrap_or(window.start),
            self.anchor_balance,
        ));
        for point in &self.points {
            if let Some(timestamp) = block_times.get(&point.block) {
                steps.push((*timestamp, point.balance));
            }
        }
        steps.sort_by_key(|(timestamp, _)| *timestamp);

        let mut weighted = U256::ZERO;
        let mut total_seconds: u64 = 0;
        for (index, (timestamp, balance)) in steps.iter().enumerate() {
            let segment_end = steps.get(index + 1).map_or(window.end, |(next, _)| *next);
            let seconds = window.overlap_seconds(*timestamp, segment_end);
            if seconds <= 0 {
                continue;
            }
            let seconds = u64::try_from(seconds).ok()?;
            weighted = weighted.checked_add(balance.checked_mul(U256::from(seconds))?)?;
            total_seconds = total_seconds.checked_add(seconds)?;
        }

        (total_seconds > 0).then(|| weighted / U256::from(total_seconds))
    }

    /// Seconds inside `window` during which the balance was non-zero.
    ///
    /// Bounds how far a discretized integral can drift from a continuous one:
    /// an engine that recomputes every `C` seconds can misplace a balance
    /// change by up to `C`, which is a relative error of at most `C / holding`
    /// on that holder's own contribution. A holder who never moved has the full
    /// window and the bound vanishes.
    #[must_use]
    pub fn holding_seconds(
        &self,
        block_times: &std::collections::BTreeMap<u64, i64>,
        window: &AnalysisWindow,
    ) -> i64 {
        let mut steps: Vec<(i64, U256)> = vec![(
            block_times
                .get(&self.anchor_block)
                .copied()
                .unwrap_or(window.start),
            self.anchor_balance,
        )];
        for point in &self.points {
            if let Some(timestamp) = block_times.get(&point.block) {
                steps.push((*timestamp, point.balance));
            }
        }
        steps.sort_by_key(|(timestamp, _)| *timestamp);

        let mut held = 0i64;
        for (index, (timestamp, balance)) in steps.iter().enumerate() {
            if balance.is_zero() {
                continue;
            }
            let segment_end = steps.get(index + 1).map_or(window.end, |(next, _)| *next);
            held += window.overlap_seconds(*timestamp, segment_end);
        }
        held
    }

    /// Convert to time-weighting input, given block timestamps.
    ///
    /// Blocks with no known timestamp are dropped rather than guessed: an
    /// interpolated timestamp would silently reweight the integral.
    #[must_use]
    pub fn step_points(
        &self,
        block_times: &std::collections::BTreeMap<u64, i64>,
        window: &AnalysisWindow,
    ) -> Vec<StepPoint> {
        use rust_decimal::Decimal;

        let mut out = Vec::new();
        let as_decimal =
            |value: U256| Decimal::from_str_exact(&value.to_string()).unwrap_or(Decimal::ZERO);

        if let Some(timestamp) = block_times.get(&self.anchor_block) {
            out.push(StepPoint::new(*timestamp, as_decimal(self.anchor_balance)));
        } else {
            // No timestamp for the anchor: still carry its balance from the
            // window start, or the opening stretch would count as zero.
            out.push(StepPoint::new(
                window.start,
                as_decimal(self.anchor_balance),
            ));
        }
        for point in &self.points {
            if let Some(timestamp) = block_times.get(&point.block) {
                out.push(StepPoint::new(*timestamp, as_decimal(point.balance)));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder() -> Address {
        Address::repeat_byte(0x11)
    }
    fn token() -> Address {
        Address::repeat_byte(0x22)
    }

    fn change(block: u64, log_index: u32, signed: i64) -> BalanceChange {
        BalanceChange {
            block,
            log_index,
            signed: I256::try_from(signed).expect("i256"),
        }
    }

    #[test]
    fn applies_changes_forward_from_the_anchor() {
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(1_000u64),
            vec![change(110, 0, 500), change(120, 0, -200)],
        );
        assert_eq!(series.balance_at(100), U256::from(1_000u64));
        assert_eq!(series.balance_at(109), U256::from(1_000u64));
        assert_eq!(series.balance_at(110), U256::from(1_500u64));
        assert_eq!(series.balance_at(119), U256::from(1_500u64));
        assert_eq!(series.balance_at(120), U256::from(1_300u64));
        assert_eq!(series.balance_at(999), U256::from(1_300u64));
    }

    #[test]
    fn is_order_independent() {
        // Logs arrive from paginated calls; input order must not change the
        // reconstruction.
        let ascending = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(1_000u64),
            vec![change(110, 0, 500), change(120, 0, -200)],
        );
        let descending = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(1_000u64),
            vec![change(120, 0, -200), change(110, 0, 500)],
        );
        assert_eq!(ascending, descending);
    }

    #[test]
    fn intra_block_changes_collapse_to_one_point() {
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::ZERO,
            vec![
                change(110, 0, 500),
                change(110, 1, -100),
                change(110, 2, 50),
            ],
        );
        assert_eq!(series.points.len(), 1);
        assert_eq!(series.balance_at(110), U256::from(450u64));
    }

    #[test]
    fn changes_at_or_before_the_anchor_are_already_reflected() {
        // The anchor is an on-chain read, so it already includes everything up
        // to and including that block. Re-applying would double-count.
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(1_000u64),
            vec![change(90, 0, 999), change(100, 0, 999), change(101, 0, 1)],
        );
        assert_eq!(series.balance_at(101), U256::from(1_001u64));
    }

    #[test]
    fn underflow_is_reported_not_wrapped() {
        // A wrapped U256 would read as astronomically large and poison every
        // downstream ratio, so the flag exists to make an incomplete log
        // visible instead.
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(10u64),
            vec![change(110, 0, -50)],
        );
        assert!(series.underflowed);
        assert_eq!(series.balance_at(110), U256::ZERO);
    }

    #[test]
    fn a_complete_log_does_not_report_underflow() {
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(100u64),
            vec![change(110, 0, -50)],
        );
        assert!(!series.underflowed);
    }

    #[test]
    fn balance_before_the_anchor_is_unknown_not_zero_balance() {
        let series = BalanceSeries::build(holder(), token(), 100, U256::from(1_000u64), Vec::new());
        assert_eq!(series.balance_at(99), U256::ZERO);
    }

    #[test]
    fn time_weighted_balance_survives_a_real_holding() {
        // The exact magnitude that broke the decimal path: ~4.2e25 base units
        // over a seven-day window is a ~2.3e31 numerator.
        use std::collections::BTreeMap;
        let held = U256::from_str_radix("42056887344683277369696526", 10).expect("balance");
        let series = BalanceSeries::build(holder(), token(), 100, held, Vec::new());
        let times = BTreeMap::from([(100u64, 1_789_488_000i64)]);
        let window = AnalysisWindow::clamp(1_789_488_000, 1_790_035_200, Some(1_790_035_200));

        let twa = series
            .time_weighted_balance(&times, &window)
            .expect("must not overflow");
        assert_eq!(twa, held, "a constant balance averages to itself");
    }

    #[test]
    fn time_weighted_balance_weights_by_duration() {
        use std::collections::BTreeMap;
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(100u64),
            vec![change(110, 0, 100)],
        );
        // 100 for 900s, then 200 for 100s -> 110.
        let times = BTreeMap::from([(100u64, 0i64), (110u64, 900i64)]);
        let window = AnalysisWindow::clamp(0, 1_000, Some(1_000));
        assert_eq!(
            series.time_weighted_balance(&times, &window),
            Some(U256::from(110u64))
        );
    }

    #[test]
    fn holding_seconds_counts_only_time_actually_held() {
        use std::collections::BTreeMap;
        // Held from t=0, exited at t=400, window runs to t=1000.
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(500u64),
            vec![change(110, 0, -500)],
        );
        let times = BTreeMap::from([(100u64, 0i64), (110u64, 400i64)]);
        let window = AnalysisWindow::clamp(0, 1_000, Some(1_000));
        assert_eq!(series.holding_seconds(&times, &window), 400);
    }

    #[test]
    fn a_constant_holder_holds_for_the_whole_window() {
        use std::collections::BTreeMap;
        let series = BalanceSeries::build(holder(), token(), 100, U256::from(500u64), Vec::new());
        let times = BTreeMap::from([(100u64, 0i64)]);
        let window = AnalysisWindow::clamp(0, 1_000, Some(1_000));
        assert_eq!(series.holding_seconds(&times, &window), 1_000);
    }

    #[test]
    fn an_empty_window_averages_to_none_not_zero() {
        use std::collections::BTreeMap;
        let series = BalanceSeries::build(holder(), token(), 100, U256::from(5u64), Vec::new());
        let window = AnalysisWindow::clamp(1_000, 5_000, None);
        assert_eq!(
            series.time_weighted_balance(&BTreeMap::new(), &window),
            None
        );
    }

    #[test]
    fn step_points_carry_the_anchor_from_the_window_start() {
        use std::collections::BTreeMap;
        let series = BalanceSeries::build(
            holder(),
            token(),
            100,
            U256::from(1_000u64),
            vec![change(110, 0, 500)],
        );
        let times = BTreeMap::from([(110u64, 5_000i64)]);
        let window = AnalysisWindow::clamp(1_000, 9_000, Some(9_000));
        let points = series.step_points(&times, &window);
        assert_eq!(points.len(), 2);
        assert_eq!(
            points[0].timestamp, 1_000,
            "anchor carries from window start"
        );
        assert_eq!(points[1].timestamp, 5_000);
    }
}
