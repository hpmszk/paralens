//! L10 — wallet economics: realized PnL and **sellable** unrealized PnL as plain
//! numbers, so the classifier and the smart-money ranking can compare wallets.
//!
//! The customer-facing [`compute_portfolio_pnl`](crate::presentation::report::compute_portfolio_pnl)
//! returns formatted `DisplayMoney` and marks open lots at their raw price.
//! Ranking needs two things that differs from: numeric values, and a mark that
//! has passed the liquidity **haircut** so phantom value from thin/manipulated
//! pools cannot inflate a wallet's standing (correctness gate G3). This module
//! replays the same FIFO engine but reads the sellable figure and converts to
//! `f64`.

use std::collections::BTreeMap;

use alloy_primitives::Address;
use serde::{Deserialize, Serialize};

use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l6_economic::policy::{FixedPointAmount, PinnedPrice};

use crate::position_accounting::policy::{AccountingPolicy, LotSelectionMethod, MarkPolicy};
use crate::position_accounting::replay::{ReplayEngine, ReplayRecord};
use crate::position_accounting::storage::PositionStore;
use crate::position_accounting::trajectory::{
    PositionHistory, PositionKey, PositionPoint, PositionTrajectory,
};
use crate::position_accounting::valuation::ValuationSnapshot;
use crate::position_accounting::{
    unrealized_pnl_for_subject_sellable, AccountingSubject, InMemoryPositionStore, LotReplayEngine,
    PositionAccount,
};

/// Numeric wallet economics over the analyzed window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletEconomics {
    /// Realized PnL in USD from disposals matched to acquisitions in the window.
    /// `None` when no priced disposals occurred.
    pub realized_usd: Option<f64>,
    /// Sellable (liquidity-haircut) unrealized PnL of open inventory, marked to
    /// the latest on-chain prices. `None` when there is no priced open inventory.
    pub unrealized_sellable_usd: Option<f64>,
    /// Number of disposals that produced a valued realized figure.
    pub realized_disposals: usize,
    /// `realized + sellable-unrealized`, when at least one leg is priced. The
    /// figure the leaderboard ranks on — never raw unrealized.
    pub total_pnl_usd: Option<f64>,
}

impl WalletEconomics {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            realized_usd: None,
            unrealized_sellable_usd: None,
            realized_disposals: 0,
            total_pnl_usd: None,
        }
    }
}

/// What the replay knows about `wallet`'s protocol positions, beyond PnL.
///
/// The replay has always computed this — `apply_report` folds `position_deltas`
/// into the store on every record — and every production driver then dropped the
/// store on the floor. This is the same state, returned instead of discarded.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct WalletPositions {
    /// Terminal balance per `(venue, kind, asset)` at the end of the window.
    pub accounts: Vec<PositionAccount>,
    /// Balance over time for the same set. Empty when no position delta carried
    /// a quantity.
    pub history: PositionHistory,
    /// First and last block of the replayed window, so persistence and
    /// retention can be measured against the window the caller actually asked
    /// for rather than against the positions' own extent.
    pub first_block: u64,
    pub last_block: u64,
}

/// Replay `records` under FIFO and compute realized + sellable-unrealized PnL for
/// `wallet`. `latest_prices` is the most recent pinned price per asset lane, used
/// to mark open lots.
///
/// Thin wrapper over [`compute_wallet_economics_with_positions`] for callers that
/// only want the PnL scalars.
#[must_use]
pub fn compute_wallet_economics(
    wallet: Address,
    chain_id: u64,
    records: Vec<ReplayRecord>,
    latest_prices: BTreeMap<LaneId, PinnedPrice>,
) -> WalletEconomics {
    compute_wallet_economics_with_positions(wallet, chain_id, records, latest_prices).0
}

/// One replay, both answers: the PnL scalars and the protocol position state.
///
/// Callers that need positions must use this rather than replaying a second
/// time — a second replay is not just wasteful, it is a second chance to
/// disagree with the first.
#[must_use]
pub fn compute_wallet_economics_with_positions(
    wallet: Address,
    chain_id: u64,
    mut records: Vec<ReplayRecord>,
    latest_prices: BTreeMap<LaneId, PinnedPrice>,
) -> (WalletEconomics, WalletPositions) {
    if records.is_empty() {
        return (WalletEconomics::empty(), WalletPositions::default());
    }

    records.sort_by(|a, b| {
        (a.block_number, a.tx_index, &a.report_hash).cmp(&(
            b.block_number,
            b.tx_index,
            &b.report_hash,
        ))
    });

    let policy = AccountingPolicy {
        policy_id: "wallet-engine-fifo".into(),
        lot_selection: LotSelectionMethod::Fifo,
        mark_policy: MarkPolicy::MarkToMarket,
    };
    let subject = AccountingSubject {
        chain_id,
        address: wallet,
    };
    let mut store = InMemoryPositionStore::new();
    let mut engine = LotReplayEngine::new();
    let last_block = records.last().map(|r| r.block_number).unwrap_or(0);
    let mut recorder = TrajectoryRecorder::default();
    for record in &records {
        let _ = engine.apply_report(&mut store, &policy, record);
        // Sample after each record rather than deriving from the deltas
        // directly: the store is what `apply_position_deltas` actually wrote,
        // including its saturate-at-zero rule, so the trajectory cannot drift
        // from the balance the ledger reports.
        if let Ok(accounts) = store.position_accounts(&subject) {
            recorder.observe(record.block_number, &accounts);
        }
    }

    let realized = engine.realized_pnl_for(wallet).as_ref().map(fixed_to_f64);
    let realized_disposals = engine
        .realized_events()
        .iter()
        .filter(|e| e.subject == wallet && e.realized_pnl.is_some())
        .count();

    let snapshot = ValuationSnapshot {
        snapshot_id: "wallet-engine-latest".into(),
        chain_id,
        block_number: last_block,
        prices: latest_prices,
    };
    let unrealized_sellable = unrealized_pnl_for_subject_sellable(&store, &subject, &snapshot)
        .as_ref()
        .map(fixed_to_f64);

    let total_pnl_usd = match (realized, unrealized_sellable) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
    };

    let positions = WalletPositions {
        accounts: store.position_accounts(&subject).unwrap_or_default(),
        history: recorder.finish(subject.clone()),
        first_block: records.first().map_or(0, |r| r.block_number),
        last_block,
    };

    (
        WalletEconomics {
            realized_usd: realized,
            unrealized_sellable_usd: unrealized_sellable,
            realized_disposals,
            total_pnl_usd,
        },
        positions,
    )
}

/// Folds a trajectory out of the per-record position-account snapshots.
///
/// Records a point only where a balance actually changes, so an untouched
/// position costs one point rather than one per transaction in the window.
#[derive(Default)]
struct TrajectoryRecorder {
    seen: BTreeMap<PositionKey, Vec<PositionPoint>>,
    last: BTreeMap<PositionKey, alloy_primitives::U256>,
}

impl TrajectoryRecorder {
    fn observe(&mut self, block_number: u64, accounts: &[PositionAccount]) {
        for account in accounts {
            let key = PositionKey {
                venue: account.key,
                kind: account.kind,
                asset: account.asset,
            };
            if self.last.get(&key) == Some(&account.balance) {
                continue;
            }
            self.last.insert(key, account.balance);
            self.seen.entry(key).or_default().push(PositionPoint {
                block_number,
                balance: account.balance,
            });
        }
    }

    fn finish(self, subject: AccountingSubject) -> PositionHistory {
        PositionHistory {
            trajectories: self
                .seen
                .into_iter()
                .map(|(key, points)| PositionTrajectory {
                    subject: subject.clone(),
                    key,
                    points,
                })
                .collect(),
        }
    }
}

/// Convert a fixed-point USD amount to `f64`. USD magnitudes and scales
/// (≤ 18) are comfortably inside `f64` range; parsing the decimal string keeps
/// the sign and avoids an `I256 → i128` overflow path for pathological values.
fn fixed_to_f64(a: &FixedPointAmount) -> f64 {
    let raw: f64 = a.value.to_string().parse().unwrap_or(0.0);
    raw / 10f64.powi(a.scale as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{B256, I256};
    use paralens_txn::l6_economic::outcome::{TransactionEconomicOutcome, TransactionOutcomeKind};
    use paralens_txn::l6_economic::policy::EconomicPolicy;
    use paralens_txn::l6_economic::position_delta::{
        AssetDelta, DebtDelta, PositionDelta, PositionEffect, PositionKey as DeltaKey,
        PositionKind, PositionSource,
    };

    use crate::position_accounting::PositionAccountKind;

    const CHAIN: u64 = 1;

    /// One record carrying a single signed position delta, mirroring the helper
    /// the position-accounting tests use.
    fn position_record(
        block: u64,
        subject: Address,
        venue: B256,
        kind: PositionKind,
        asset: LaneId,
        signed: i64,
    ) -> ReplayRecord {
        let quantity = I256::try_from(signed).expect("i256");
        let is_debt = matches!(kind, PositionKind::DebtPosition);
        let delta = PositionDelta {
            subject: Some(subject),
            key: DeltaKey {
                scope_id: 0,
                kind,
                source: PositionSource::Intent(0),
            },
            effect: PositionEffect::Modify,
            asset_deltas: if is_debt {
                Vec::new()
            } else {
                vec![AssetDelta {
                    asset,
                    signed_quantity: quantity,
                }]
            },
            debt_deltas: if is_debt {
                vec![DebtDelta {
                    asset,
                    signed_quantity: quantity,
                }]
            } else {
                Vec::new()
            },
            venue: Some(venue),
            evidence: Vec::new(),
        };

        ReplayRecord {
            chain_id: CHAIN,
            block_number: block,
            block_hash: B256::repeat_byte(block as u8),
            tx_index: 0,
            report_hash: format!("wallet-position-{block}"),
            outcome: TransactionEconomicOutcome {
                kind: TransactionOutcomeKind::ValueAndPositionDeltas,
                subject: Some(subject),
                inventory_deltas: Vec::new(),
                position_deltas: vec![delta],
                structural_profit: Vec::new(),
                costs: Vec::new(),
                priced_deltas: Vec::new(),
                realized_pnl: Vec::new(),
                unsupported_accounting_claims: Vec::new(),
                refusals: Vec::new(),
                policy: EconomicPolicy::default(),
            },
        }
    }

    #[test]
    fn the_replay_now_returns_position_state_instead_of_discarding_it() {
        // The regression this whole phase exists to prevent: the replay has
        // always computed these balances and every production driver dropped
        // them.
        let actor = Address::repeat_byte(0x31);
        let market = B256::repeat_byte(0x01);
        let asset = B256::repeat_byte(0xaa);

        let (_economics, positions) = compute_wallet_economics_with_positions(
            actor,
            CHAIN,
            vec![
                position_record(
                    1,
                    actor,
                    market,
                    PositionKind::LendingPosition,
                    asset,
                    1_000,
                ),
                position_record(2, actor, market, PositionKind::LendingPosition, asset, 500),
            ],
            BTreeMap::new(),
        );

        assert_eq!(positions.accounts.len(), 1);
        assert_eq!(
            positions.accounts[0].balance,
            alloy_primitives::U256::from(1_500u64)
        );
        assert_eq!(positions.accounts[0].kind, PositionAccountKind::Lending);
        assert_eq!(positions.accounts[0].key, market);
    }

    #[test]
    fn supply_and_debt_are_separate_trajectories_in_the_same_market() {
        // The loop shape: a netted balance would report zero exposure for an
        // address that is in fact levered.
        let actor = Address::repeat_byte(0x32);
        let market = B256::repeat_byte(0x02);
        let asset = B256::repeat_byte(0xbb);

        let (_, positions) = compute_wallet_economics_with_positions(
            actor,
            CHAIN,
            vec![
                position_record(
                    1,
                    actor,
                    market,
                    PositionKind::LendingPosition,
                    asset,
                    1_000,
                ),
                position_record(2, actor, market, PositionKind::DebtPosition, asset, 800),
                position_record(3, actor, market, PositionKind::LendingPosition, asset, 800),
            ],
            BTreeMap::new(),
        );

        assert_eq!(positions.history.supply_side().count(), 1);
        assert_eq!(positions.history.debt_side().count(), 1);

        let supply = positions.history.supply_side().next().expect("supply");
        let debt = positions.history.debt_side().next().expect("debt");
        assert_eq!(
            supply.final_balance(),
            alloy_primitives::U256::from(1_800u64)
        );
        assert_eq!(debt.final_balance(), alloy_primitives::U256::from(800u64));
    }

    #[test]
    fn a_trajectory_records_the_path_not_just_the_endpoint() {
        let actor = Address::repeat_byte(0x33);
        let market = B256::repeat_byte(0x03);
        let asset = B256::repeat_byte(0xcc);

        let (_, positions) = compute_wallet_economics_with_positions(
            actor,
            CHAIN,
            vec![
                position_record(10, actor, market, PositionKind::LendingPosition, asset, 900),
                position_record(
                    20,
                    actor,
                    market,
                    PositionKind::LendingPosition,
                    asset,
                    -900,
                ),
            ],
            BTreeMap::new(),
        );

        let t = positions
            .history
            .trajectories
            .first()
            .expect("one trajectory");
        // Peak 900, ended at zero: an address that supplied and left. A
        // terminal-balance-only ledger reports this identically to an address
        // that never showed up.
        assert_eq!(t.max_balance(), alloy_primitives::U256::from(900u64));
        assert_eq!(t.final_balance(), alloy_primitives::U256::ZERO);
        assert!(t.fully_exited());
        assert_eq!(t.first_block(), Some(10));
        assert_eq!(t.held_blocks(0, 30), 10);
    }

    #[test]
    fn an_unchanged_balance_does_not_accumulate_points() {
        let actor = Address::repeat_byte(0x34);
        let market = B256::repeat_byte(0x04);
        let asset = B256::repeat_byte(0xdd);

        // Three records, but only the first moves this position.
        let mut records = vec![position_record(
            1,
            actor,
            market,
            PositionKind::LendingPosition,
            asset,
            100,
        )];
        for block in 2..=5 {
            records.push(position_record(
                block,
                actor,
                market,
                PositionKind::LendingPosition,
                asset,
                0,
            ));
        }

        let (_, positions) =
            compute_wallet_economics_with_positions(actor, CHAIN, records, BTreeMap::new());
        let t = positions.history.trajectories.first().expect("trajectory");
        assert_eq!(t.points.len(), 1, "one change, one point");
    }

    #[test]
    fn a_wallet_with_no_position_activity_reports_empty_rather_than_absent() {
        let (_, positions) = compute_wallet_economics_with_positions(
            Address::repeat_byte(0x35),
            CHAIN,
            Vec::new(),
            BTreeMap::new(),
        );
        assert!(positions.accounts.is_empty());
        assert!(positions.history.is_empty());
    }
}
