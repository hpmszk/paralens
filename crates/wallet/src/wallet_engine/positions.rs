//! Position-derived behavioral features.
//!
//! The existing [`FeatureVector`](super::FeatureVector) is entirely MEV- and
//! trading-shaped: flash loans, cyclic arbitrage, reverts, one-tx-per-block.
//! None of it describes *capital* — how levered a position is, how long it
//! stayed, whether it was unwound the moment an incentive ended. These features
//! close that gap, computed from the position trajectories the replay already
//! produces.
//!
//! ## What is deliberately not here: a USD leverage number
//!
//! The obvious feature is `gross_supplied / net_equity`. It is not here, and the
//! omission is the point. The ledger holds balances in each asset's **own base
//! units**; summing 0.2 cbBTC and 9,202 USDC into a "gross" is not a small
//! approximation, it is a category error. A leverage *ratio* needs USD, USD
//! needs a priced snapshot per asset over the window, and a wallet that only
//! ever touched a lending market may have no priced lane at all.
//!
//! So this module reports the structural facts that need no prices — which
//! venues carry debt beside supply, how long positions were held, how much of
//! peak exposure survived to the end of the window — and leaves valuation to
//! the layer that owns prices. A levered address is *visible* here without a
//! number being invented for it.

use std::collections::BTreeMap;

use alloy_primitives::{B256, U256};
use serde::{Deserialize, Serialize};

use crate::position_accounting::trajectory::{PositionHistory, PositionTrajectory};
use crate::position_accounting::PositionAccountKind;

/// Structural position behavior over the replayed window.
///
/// Every field is derived from balances alone. None require prices, and none
/// sum across assets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PositionFeatures {
    /// Distinct venues (Morpho markets, Aave pools) with any position.
    pub venues: usize,
    /// Venues where the address holds **both** a supply and a debt balance.
    ///
    /// This is structural leverage without a price: you cannot be levered on a
    /// venue where you have not borrowed. It is a count of venues, not a ratio,
    /// because the ratio needs USD — see the module note.
    pub levered_venues: usize,
    /// `levered_venues / venues`, or 0 when there are no positions.
    pub levered_venue_pct: f64,
    /// Times a supply increased on a venue *after* a debt increase on that same
    /// venue.
    ///
    /// **This is an alternation count, not a proof of funding.** A genuine loop
    /// — borrow, then redeposit the borrowed asset — produces this pattern, but
    /// so does an address that happens to add collateral after borrowing for an
    /// unrelated reason. Proving the borrowed value funded the deposit needs
    /// value tracing this layer does not do, so the name says what is measured.
    pub supply_after_borrow_cycles: usize,
    /// Share of the window during which at least one position was open, 0–1.
    pub position_persistence: f64,
    /// Share of positions that ended the window at zero having once been
    /// non-zero — capital that arrived and left inside the window.
    pub fully_exited_pct: f64,
    /// Mean of `final_balance / max_balance` across positions, 0–1.
    ///
    /// 1.0 means every position ended at its peak; near 0 means exposure was
    /// built and then unwound. Computed per position and then averaged, so it
    /// never compares one asset's units against another's.
    pub retained_exposure_ratio: f64,
}

/// Compute [`PositionFeatures`] over `[first_block, last_block]`.
///
/// An empty history yields the default — all zeros — rather than an absence, so
/// a wallet with no protocol positions is distinguishable from one that was
/// never measured only by looking at `venues`.
#[must_use]
pub fn position_features(
    history: &PositionHistory,
    first_block: u64,
    last_block: u64,
) -> PositionFeatures {
    if history.is_empty() {
        return PositionFeatures::default();
    }

    let venues = history.venues();
    let levered = levered_venues(history);
    let venue_count = venues.len();

    let window = last_block.saturating_sub(first_block);
    let persistence = if window == 0 {
        // A single-block window is not zero coverage; any open position covers
        // all of it. Reporting 0 here would read as "never held".
        f64::from(u8::from(
            history
                .trajectories
                .iter()
                .any(|t| !t.final_balance().is_zero()),
        ))
    } else {
        let held = history
            .trajectories
            .iter()
            .map(|t| t.held_blocks(first_block, last_block))
            .max()
            .unwrap_or(0);
        (held as f64 / window as f64).clamp(0.0, 1.0)
    };

    let total = history.trajectories.len() as f64;
    let exited = history
        .trajectories
        .iter()
        .filter(|t| t.fully_exited())
        .count() as f64;

    let retained: f64 = history.trajectories.iter().map(retained_ratio).sum::<f64>() / total;

    PositionFeatures {
        venues: venue_count,
        levered_venues: levered,
        levered_venue_pct: if venue_count == 0 {
            0.0
        } else {
            levered as f64 / venue_count as f64
        },
        supply_after_borrow_cycles: supply_after_borrow_cycles(history),
        position_persistence: persistence,
        fully_exited_pct: exited / total,
        retained_exposure_ratio: retained,
    }
}

/// `final / max` for one position, in that position's own units.
fn retained_ratio(t: &PositionTrajectory) -> f64 {
    let max = t.max_balance();
    if max.is_zero() {
        return 0.0;
    }
    // Ratio of two same-asset balances, so the precision loss of going through
    // `f64` is bounded and the result is dimensionless.
    let scale = U256::from(1_000_000u64);
    let scaled = t.final_balance().saturating_mul(scale) / max;
    let numerator: u128 = scaled.try_into().unwrap_or(u128::from(u64::MAX));
    (numerator as f64 / 1_000_000.0).clamp(0.0, 1.0)
}

fn is_supply(kind: PositionAccountKind) -> bool {
    matches!(
        kind,
        PositionAccountKind::Lending | PositionAccountKind::Lp | PositionAccountKind::Leveraged
    )
}

/// Venues carrying a supply balance and a debt balance at any point.
fn levered_venues(history: &PositionHistory) -> usize {
    let mut supply: BTreeMap<B256, bool> = BTreeMap::new();
    let mut debt: BTreeMap<B256, bool> = BTreeMap::new();
    for t in &history.trajectories {
        let touched = !t.max_balance().is_zero();
        if is_supply(t.key.kind) {
            *supply.entry(t.key.venue).or_insert(false) |= touched;
        } else if matches!(t.key.kind, PositionAccountKind::Debt) {
            *debt.entry(t.key.venue).or_insert(false) |= touched;
        }
    }
    supply
        .iter()
        .filter(|(venue, had_supply)| **had_supply && debt.get(*venue).copied().unwrap_or(false))
        .count()
}

/// Count supply increases that follow a debt increase on the same venue.
///
/// Both sides are merged into one block-ordered stream per venue, so the
/// ordering compared is the chain's, not the order trajectories happen to sit
/// in. Only *increases* count: a repayment followed by a deposit is not a loop.
fn supply_after_borrow_cycles(history: &PositionHistory) -> usize {
    #[derive(PartialEq, Clone, Copy)]
    enum Side {
        Supply,
        Debt,
    }

    let mut per_venue: BTreeMap<B256, Vec<(u64, Side)>> = BTreeMap::new();
    for t in &history.trajectories {
        let side = if is_supply(t.key.kind) {
            Side::Supply
        } else if matches!(t.key.kind, PositionAccountKind::Debt) {
            Side::Debt
        } else {
            continue;
        };
        let mut previous = U256::ZERO;
        for point in &t.points {
            if point.balance > previous {
                per_venue
                    .entry(t.key.venue)
                    .or_default()
                    .push((point.block_number, side));
            }
            previous = point.balance;
        }
    }

    let mut cycles = 0usize;
    for events in per_venue.values_mut() {
        events.sort_by_key(|(block, _)| *block);
        let mut borrowed = false;
        for (_, side) in events.iter() {
            match side {
                Side::Debt => borrowed = true,
                Side::Supply => {
                    if borrowed {
                        cycles += 1;
                        // One completed cycle; a further supply only counts
                        // after another borrow.
                        borrowed = false;
                    }
                }
            }
        }
    }
    cycles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position_accounting::state::AccountingSubject;
    use crate::position_accounting::trajectory::{PositionKey, PositionPoint};
    use alloy_primitives::Address;

    fn subject() -> AccountingSubject {
        AccountingSubject {
            chain_id: 1,
            address: Address::repeat_byte(0x01),
        }
    }

    fn traj(venue: u8, kind: PositionAccountKind, points: &[(u64, u64)]) -> PositionTrajectory {
        PositionTrajectory {
            subject: subject(),
            key: PositionKey {
                venue: B256::repeat_byte(venue),
                kind,
                asset: B256::repeat_byte(0xaa),
            },
            points: points
                .iter()
                .map(|(b, v)| PositionPoint {
                    block_number: *b,
                    balance: U256::from(*v),
                })
                .collect(),
        }
    }

    fn history(ts: Vec<PositionTrajectory>) -> PositionHistory {
        PositionHistory { trajectories: ts }
    }

    #[test]
    fn a_wallet_with_no_positions_is_all_zeros_not_a_panic() {
        let f = position_features(&history(vec![]), 0, 100);
        assert_eq!(f, PositionFeatures::default());
    }

    #[test]
    fn supply_without_debt_is_not_levered() {
        let f = position_features(
            &history(vec![traj(1, PositionAccountKind::Lending, &[(10, 500)])]),
            0,
            100,
        );
        assert_eq!(f.venues, 1);
        assert_eq!(f.levered_venues, 0);
        assert_eq!(f.levered_venue_pct, 0.0);
    }

    #[test]
    fn supply_and_debt_on_one_venue_is_levered() {
        let f = position_features(
            &history(vec![
                traj(1, PositionAccountKind::Lending, &[(10, 500)]),
                traj(1, PositionAccountKind::Debt, &[(11, 300)]),
            ]),
            0,
            100,
        );
        assert_eq!(f.venues, 1);
        assert_eq!(f.levered_venues, 1);
        assert_eq!(f.levered_venue_pct, 1.0);
    }

    #[test]
    fn debt_on_a_different_venue_does_not_make_the_first_one_levered() {
        // Supplying on market A and borrowing on market B is two unlevered
        // positions, not one levered one. Counting venues rather than the
        // wallet as a whole is what keeps this honest.
        let f = position_features(
            &history(vec![
                traj(1, PositionAccountKind::Lending, &[(10, 500)]),
                traj(2, PositionAccountKind::Debt, &[(11, 300)]),
            ]),
            0,
            100,
        );
        assert_eq!(f.venues, 2);
        assert_eq!(f.levered_venues, 0);
    }

    #[test]
    fn a_borrow_then_resupply_counts_one_cycle() {
        let f = position_features(
            &history(vec![
                traj(1, PositionAccountKind::Lending, &[(10, 500), (30, 900)]),
                traj(1, PositionAccountKind::Debt, &[(20, 300)]),
            ]),
            0,
            100,
        );
        assert_eq!(f.supply_after_borrow_cycles, 1);
    }

    #[test]
    fn supply_before_any_borrow_is_not_a_cycle() {
        // The first deposit cannot have been funded by a loan that did not
        // exist yet; only the ordering distinguishes the two.
        let f = position_features(
            &history(vec![
                traj(1, PositionAccountKind::Lending, &[(10, 500)]),
                traj(1, PositionAccountKind::Debt, &[(20, 300)]),
            ]),
            0,
            100,
        );
        assert_eq!(f.supply_after_borrow_cycles, 0);
    }

    #[test]
    fn repeated_borrow_resupply_counts_each_turn() {
        let f = position_features(
            &history(vec![
                traj(
                    1,
                    PositionAccountKind::Lending,
                    &[(10, 100), (30, 200), (50, 300)],
                ),
                traj(1, PositionAccountKind::Debt, &[(20, 50), (40, 100)]),
            ]),
            0,
            100,
        );
        assert_eq!(f.supply_after_borrow_cycles, 2);
    }

    #[test]
    fn a_decreasing_supply_is_not_a_cycle() {
        // Withdrawing after a borrow is deleveraging, the opposite shape.
        let f = position_features(
            &history(vec![
                traj(1, PositionAccountKind::Lending, &[(10, 500), (30, 200)]),
                traj(1, PositionAccountKind::Debt, &[(20, 300)]),
            ]),
            0,
            100,
        );
        assert_eq!(f.supply_after_borrow_cycles, 0);
    }

    #[test]
    fn capital_that_arrives_and_leaves_shows_as_exited_with_no_retention() {
        let f = position_features(
            &history(vec![traj(
                1,
                PositionAccountKind::Lending,
                &[(10, 900), (60, 0)],
            )]),
            0,
            100,
        );
        assert_eq!(f.fully_exited_pct, 1.0);
        assert_eq!(f.retained_exposure_ratio, 0.0);
        // Held 10..60 of a 100-block window.
        assert!((f.position_persistence - 0.5).abs() < 1e-9, "{f:?}");
    }

    #[test]
    fn a_position_held_to_the_end_retains_full_exposure() {
        let f = position_features(
            &history(vec![traj(1, PositionAccountKind::Lending, &[(10, 900)])]),
            0,
            100,
        );
        assert_eq!(f.fully_exited_pct, 0.0);
        assert_eq!(f.retained_exposure_ratio, 1.0);
        assert!((f.position_persistence - 0.9).abs() < 1e-9, "{f:?}");
    }

    #[test]
    fn partial_unwind_is_between_the_two() {
        // Peaked at 1000, ended at 250.
        let f = position_features(
            &history(vec![traj(
                1,
                PositionAccountKind::Lending,
                &[(10, 1_000), (50, 250)],
            )]),
            0,
            100,
        );
        assert!(!f.fully_exited_pct.is_nan());
        assert_eq!(f.fully_exited_pct, 0.0, "still open, so not an exit");
        assert!(
            (f.retained_exposure_ratio - 0.25).abs() < 1e-6,
            "{}",
            f.retained_exposure_ratio
        );
    }

    #[test]
    fn a_single_block_window_does_not_report_zero_persistence() {
        let f = position_features(
            &history(vec![traj(1, PositionAccountKind::Lending, &[(10, 500)])]),
            10,
            10,
        );
        assert_eq!(f.position_persistence, 1.0);
    }
}
