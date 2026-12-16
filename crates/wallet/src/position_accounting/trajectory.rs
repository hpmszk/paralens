//! Position balance over time, per `(venue, kind, asset)`.
//!
//! [`PositionAccount`](crate::position_accounting::state::PositionAccount) carries
//! the *terminal* balance of one position side. That answers "what is held now"
//! and cannot answer "how long was it held", "how large did it get", or "was it
//! still there after the campaign ended" — every question the behavioral layer
//! is built on.
//!
//! This is the cross-transaction analogue of the incentives crate's
//! `BalanceSeries`, with one important difference in provenance: `BalanceSeries`
//! reconstructs an ERC-20 balance from raw `Transfer` logs, while a trajectory
//! is folded from **classified** position deltas, so it knows the venue, the
//! side (supply vs debt) and the protocol semantics that produced each step.
//!
//! Points are recorded only where the balance *changes*. A position that sits
//! untouched for a week costs two points, not a week of blocks, and
//! [`PositionTrajectory::balance_at`] reads the step function correctly either
//! way.

use alloy_primitives::{B256, U256};

use crate::position_accounting::state::{AccountingSubject, PositionAccountKind};
use paralens_txn::l2_ledger::tvfg::LaneId;

/// The balance of one position side immediately after `block_number`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct PositionPoint {
    pub block_number: u64,
    pub balance: U256,
}

/// Identity of one position side. The venue is load-bearing: two Morpho Blue
/// markets held by one address are two trajectories, not one.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct PositionKey {
    /// Venue identifier — a Morpho Blue market id, or zero where the protocol
    /// exposes no sub-venue.
    pub venue: B256,
    pub kind: PositionAccountKind,
    pub asset: LaneId,
}

/// One position side's balance across the replayed window.
///
/// `points` is sorted by block and holds one entry per *change*. It is never
/// empty: a trajectory is only created when a delta first moves the balance.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PositionTrajectory {
    pub subject: AccountingSubject,
    pub key: PositionKey,
    pub points: Vec<PositionPoint>,
}

impl PositionTrajectory {
    /// Balance immediately after `block`.
    ///
    /// Returns zero for a block before the first recorded change — the position
    /// did not exist yet, which is a real zero rather than an unknown. This
    /// differs deliberately from `BalanceSeries::balance_at`, which returns zero
    /// for "before the anchor, therefore unknown": a trajectory is folded from
    /// the complete delta stream of the replay, so there is no pre-anchor
    /// region it cannot see. That guarantee holds only over the replayed window
    /// — see [`Self::first_block`].
    #[must_use]
    pub fn balance_at(&self, block: u64) -> U256 {
        self.points
            .iter()
            .rev()
            .find(|point| point.block_number <= block)
            .map_or(U256::ZERO, |point| point.balance)
    }

    /// The largest balance reached. Peak exposure, not closing exposure — the
    /// two differ by exactly the amount a position was unwound before the end
    /// of the window, which is the thing a retention measure needs.
    #[must_use]
    pub fn max_balance(&self) -> U256 {
        self.points
            .iter()
            .map(|point| point.balance)
            .max()
            .unwrap_or(U256::ZERO)
    }

    /// Terminal balance over the replayed window.
    #[must_use]
    pub fn final_balance(&self) -> U256 {
        self.points.last().map_or(U256::ZERO, |point| point.balance)
    }

    /// First block at which this position was observed to move.
    ///
    /// This is an entry block only if the replay window starts before the
    /// position was opened. A window that starts mid-life reports its own left
    /// edge, so callers comparing entry timing across addresses must confirm
    /// the window covers the position's opening.
    #[must_use]
    pub fn first_block(&self) -> Option<u64> {
        self.points.first().map(|point| point.block_number)
    }

    /// Last block at which this position moved.
    #[must_use]
    pub fn last_block(&self) -> Option<u64> {
        self.points.last().map(|point| point.block_number)
    }

    /// Blocks spent holding a non-zero balance within `[from, to]`.
    ///
    /// Measured in blocks rather than seconds because the replay carries block
    /// numbers and not timestamps; a caller holding a block→timestamp map can
    /// convert. Returns zero when the range is inverted.
    #[must_use]
    pub fn held_blocks(&self, from: u64, to: u64) -> u64 {
        if to < from {
            return 0;
        }
        let mut held = 0u64;
        let mut cursor = from;
        let mut balance = self.balance_at(from);
        for point in &self.points {
            if point.block_number <= from {
                continue;
            }
            if point.block_number > to {
                break;
            }
            if !balance.is_zero() {
                held = held.saturating_add(point.block_number - cursor);
            }
            cursor = point.block_number;
            balance = point.balance;
        }
        if !balance.is_zero() {
            held = held.saturating_add(to.saturating_sub(cursor));
        }
        held
    }

    /// Whether the balance ended the window at zero having once been non-zero —
    /// i.e. the position was fully exited inside the window.
    #[must_use]
    pub fn fully_exited(&self) -> bool {
        self.final_balance().is_zero() && !self.max_balance().is_zero()
    }
}

/// Every position trajectory for one subject over one replay.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PositionHistory {
    pub trajectories: Vec<PositionTrajectory>,
}

impl PositionHistory {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.trajectories.is_empty()
    }

    /// Trajectories on the supply side (`Lending`, `Lp`, `Leveraged`).
    pub fn supply_side(&self) -> impl Iterator<Item = &PositionTrajectory> {
        self.trajectories.iter().filter(|t| {
            matches!(
                t.key.kind,
                PositionAccountKind::Lending
                    | PositionAccountKind::Lp
                    | PositionAccountKind::Leveraged
            )
        })
    }

    /// Trajectories on the debt side.
    pub fn debt_side(&self) -> impl Iterator<Item = &PositionTrajectory> {
        self.trajectories
            .iter()
            .filter(|t| matches!(t.key.kind, PositionAccountKind::Debt))
    }

    /// Distinct venues touched. A proxy for how concentrated an address's
    /// position-taking is, before any USD valuation enters.
    #[must_use]
    pub fn venues(&self) -> std::collections::BTreeSet<B256> {
        self.trajectories.iter().map(|t| t.key.venue).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::Address;

    fn subject() -> AccountingSubject {
        AccountingSubject {
            chain_id: 1,
            address: Address::repeat_byte(0xab),
        }
    }

    fn trajectory(points: &[(u64, u64)]) -> PositionTrajectory {
        PositionTrajectory {
            subject: subject(),
            key: PositionKey {
                venue: B256::ZERO,
                kind: PositionAccountKind::Lending,
                asset: B256::repeat_byte(1),
            },
            points: points
                .iter()
                .map(|(block, balance)| PositionPoint {
                    block_number: *block,
                    balance: U256::from(*balance),
                })
                .collect(),
        }
    }

    #[test]
    fn balance_at_reads_the_step_function() {
        let t = trajectory(&[(100, 500), (200, 900), (300, 0)]);
        assert_eq!(t.balance_at(99), U256::ZERO, "before the first change");
        assert_eq!(t.balance_at(100), U256::from(500));
        assert_eq!(t.balance_at(150), U256::from(500), "holds between points");
        assert_eq!(t.balance_at(250), U256::from(900));
        assert_eq!(t.balance_at(10_000), U256::ZERO, "after a full exit");
    }

    #[test]
    fn peak_and_terminal_exposure_differ_for_an_unwound_position() {
        // The whole point of recording a trajectory rather than a balance: this
        // address supplied 900 and left nothing behind.
        let t = trajectory(&[(100, 500), (200, 900), (300, 0)]);
        assert_eq!(t.max_balance(), U256::from(900));
        assert_eq!(t.final_balance(), U256::ZERO);
        assert!(t.fully_exited());
    }

    #[test]
    fn a_position_still_open_is_not_an_exit() {
        let t = trajectory(&[(100, 500)]);
        assert!(!t.fully_exited());
        assert_eq!(t.final_balance(), U256::from(500));
    }

    #[test]
    fn held_blocks_counts_only_non_zero_stretches() {
        // Held 100..300 (200 blocks), flat zero from 300.
        let t = trajectory(&[(100, 500), (300, 0)]);
        assert_eq!(t.held_blocks(0, 1_000), 200);
    }

    #[test]
    fn held_blocks_clamps_to_the_requested_range() {
        let t = trajectory(&[(100, 500), (300, 0)]);
        assert_eq!(t.held_blocks(150, 250), 100, "window inside the holding");
        assert_eq!(t.held_blocks(400, 900), 0, "window after the exit");
        assert_eq!(t.held_blocks(900, 400), 0, "inverted range");
    }

    #[test]
    fn held_blocks_handles_a_reopened_position() {
        // Out between 200 and 400; those 200 blocks must not be counted.
        let t = trajectory(&[(100, 500), (200, 0), (400, 700), (600, 0)]);
        assert_eq!(t.held_blocks(0, 1_000), 300);
    }

    #[test]
    fn history_splits_supply_from_debt() {
        let mut debt = trajectory(&[(100, 50)]);
        debt.key.kind = PositionAccountKind::Debt;
        let history = PositionHistory {
            trajectories: vec![trajectory(&[(100, 500)]), debt],
        };
        assert_eq!(history.supply_side().count(), 1);
        assert_eq!(history.debt_side().count(), 1);
    }
}
