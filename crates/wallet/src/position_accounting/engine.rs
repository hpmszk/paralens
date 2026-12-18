//! Concrete multi-transaction accounting engine.
//!
//! Implements the scaffolding contracts: an in-memory [`PositionStore`], a
//! lot-tracking [`ReplayEngine`] that produces realized PnL via disposal
//! matching, mark-to-market unrealized PnL, and checkpoint-based reorg rewind.
//!
//! All money math reuses [`paralens_txn::economic_valuation::add_fixed_point`] so
//! scales are aligned, never silently dropped.

use std::collections::BTreeMap;

use alloy_primitives::{B256, I256, U256};

use crate::position_accounting::event::RealizationEvent;
use crate::position_accounting::lot::InventoryLot;
use crate::position_accounting::policy::{AccountingPolicy, LotSelectionMethod};
use crate::position_accounting::reorg::{ReorgHandler, ReorgPlan};
use crate::position_accounting::replay::{ReplayCursor, ReplayEngine, ReplayError, ReplayRecord};
use crate::position_accounting::state::{
    AccountingSubject, InventoryAccount, PositionAccount, PositionAccountKind,
};
use crate::position_accounting::storage::{PositionStore, StoreError};
use crate::position_accounting::valuation::{UnrealizedPnl, ValuationSnapshot};
use paralens_txn::economic_valuation::add_fixed_point;
use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::l6_economic::policy::{FixedPointAmount, PinnedPrice};

// ---------------------------------------------------------------------------
// Money helpers
// ---------------------------------------------------------------------------

fn zero(scale: u32) -> FixedPointAmount {
    FixedPointAmount {
        value: I256::ZERO,
        scale,
    }
}

fn negate(amount: &FixedPointAmount) -> FixedPointAmount {
    FixedPointAmount {
        value: -amount.value,
        scale: amount.scale,
    }
}

fn magnitude(amount: &FixedPointAmount) -> FixedPointAmount {
    FixedPointAmount {
        value: if amount.value.is_negative() {
            -amount.value
        } else {
            amount.value
        },
        scale: amount.scale,
    }
}

fn to_i256(value: U256) -> I256 {
    I256::try_from(value).unwrap_or(I256::MAX)
}

fn pow10_i256(decimals: u8) -> I256 {
    let mut value = I256::try_from(1i64).expect("1 fits");
    let ten = I256::try_from(10i64).expect("10 fits");
    for _ in 0..decimals {
        value = value.saturating_mul(ten);
    }
    value
}

/// Proportional cost split: `cost * take / total`, preserving scale.
fn split_cost(cost: &FixedPointAmount, take: U256, total: U256) -> FixedPointAmount {
    let total_i = to_i256(total);
    if total_i.is_zero() {
        return zero(cost.scale);
    }
    let value = cost
        .value
        .checked_mul(to_i256(take))
        .map(|product| product / total_i)
        .unwrap_or(I256::ZERO);
    FixedPointAmount {
        value,
        scale: cost.scale,
    }
}

/// USD market value of `quantity` whole units priced by `price`.
fn market_value(quantity: U256, price: &PinnedPrice) -> FixedPointAmount {
    let divisor = pow10_i256(price.asset_decimals);
    let value = if divisor.is_zero() {
        I256::ZERO
    } else {
        to_i256(quantity)
            .checked_mul(price.price.value)
            .map(|product| product / divisor)
            .unwrap_or(I256::ZERO)
    };
    FixedPointAmount {
        value,
        scale: price.price.scale,
    }
}

fn sum_amount(acc: Option<FixedPointAmount>, value: FixedPointAmount) -> Option<FixedPointAmount> {
    Some(match acc {
        None => value,
        Some(current) => add_fixed_point(current, &value),
    })
}

// ---------------------------------------------------------------------------
// In-memory store with reorg checkpoints
// ---------------------------------------------------------------------------

type AccountKey = (AccountingSubject, LaneId);

#[derive(Debug, Clone, Default)]
struct StoreState {
    cursor: Option<ReplayCursor>,
    accounts: BTreeMap<AccountKey, InventoryAccount>,
    realization_events: Vec<RealizationEvent>,
    /// Position balances keyed by `(subject, venue, kind, asset)`. Part of
    /// `StoreState` so a reorg checkpoint rewinds positions alongside
    /// inventory rather than leaving them stranded in the future.
    positions: BTreeMap<
        (
            AccountingSubject,
            alloy_primitives::B256,
            crate::position_accounting::state::PositionAccountKind,
            LaneId,
        ),
        PositionAccount,
    >,
}

/// Deterministic in-memory [`PositionStore`] that keeps a checkpoint after each
/// applied block so a reorg can rewind to a prior block exactly.
#[derive(Debug, Clone, Default)]
pub struct InMemoryPositionStore {
    state: StoreState,
    /// (block_number, state-after-block) checkpoints, oldest first.
    checkpoints: Vec<(u64, StoreState)>,
}

impl InMemoryPositionStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn balance_of(&self, subject: &AccountingSubject, asset: LaneId) -> U256 {
        self.state
            .accounts
            .get(&(subject.clone(), asset))
            .map(|account| account.balance)
            .unwrap_or(U256::ZERO)
    }

    /// Realization events recorded through the store, in applied order. Unlike
    /// [`LotReplayEngine::realized_events`] these participate in checkpoints,
    /// so a reorg rewind drops the events of rewound blocks too.
    #[must_use]
    pub fn realization_events(&self) -> &[RealizationEvent] {
        &self.state.realization_events
    }
}

impl PositionStore for InMemoryPositionStore {
    fn replay_cursor(&self) -> Result<Option<ReplayCursor>, StoreError> {
        Ok(self.state.cursor.clone())
    }

    fn put_replay_cursor(&mut self, cursor: ReplayCursor) -> Result<(), StoreError> {
        self.state.cursor = Some(cursor);
        Ok(())
    }

    fn inventory_accounts(
        &self,
        subject: &AccountingSubject,
    ) -> Result<Vec<InventoryAccount>, StoreError> {
        Ok(self
            .state
            .accounts
            .iter()
            .filter(|((account_subject, _), _)| account_subject == subject)
            .map(|(_, account)| account.clone())
            .collect())
    }

    fn position_accounts(
        &self,
        subject: &AccountingSubject,
    ) -> Result<Vec<PositionAccount>, StoreError> {
        Ok(self
            .state
            .positions
            .iter()
            .filter(|((account_subject, _, _, _), _)| account_subject == subject)
            .map(|(_, account)| account.clone())
            .collect())
    }

    fn upsert_position_account(&mut self, account: PositionAccount) -> Result<(), StoreError> {
        self.state.positions.insert(
            (
                account.subject.clone(),
                account.key,
                account.kind,
                account.asset,
            ),
            account,
        );
        Ok(())
    }

    fn inventory_account(
        &self,
        subject: &AccountingSubject,
        asset: LaneId,
    ) -> Result<Option<InventoryAccount>, StoreError> {
        Ok(self.state.accounts.get(&(subject.clone(), asset)).cloned())
    }

    fn upsert_inventory_account(&mut self, account: InventoryAccount) -> Result<(), StoreError> {
        self.state
            .accounts
            .insert((account.subject.clone(), account.asset), account);
        Ok(())
    }

    fn record_realization_events(&mut self, events: &[RealizationEvent]) -> Result<(), StoreError> {
        if let Some(hash) = events.first().map(|event| &event.disposal_report_hash) {
            // Re-applying a report replaces its events instead of duplicating.
            self.state
                .realization_events
                .retain(|event| &event.disposal_report_hash != hash);
        }
        self.state.realization_events.extend_from_slice(events);
        Ok(())
    }

    /// Snapshot current state as the checkpoint for `block_number`. Replacing an
    /// existing checkpoint for the same block keeps the latest applied state.
    fn checkpoint(&mut self, block_number: u64) {
        self.checkpoints.retain(|(block, _)| *block != block_number);
        self.checkpoints.push((block_number, self.state.clone()));
        self.checkpoints.sort_by_key(|(block, _)| *block);
    }

    fn rewind_to_block(&mut self, block_number: u64) -> Result<Option<ReplayCursor>, StoreError> {
        let restored = self
            .checkpoints
            .iter()
            .rev()
            .find(|(block, _)| *block <= block_number)
            .map(|(_, state)| state.clone());
        match restored {
            Some(state) => {
                self.state = state;
                self.checkpoints.retain(|(block, _)| *block <= block_number);
                Ok(self.state.cursor.clone())
            }
            None => {
                // No checkpoint that old: reset to empty.
                self.state = StoreState::default();
                self.checkpoints.clear();
                Ok(None)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Lot-tracking replay engine
// ---------------------------------------------------------------------------

/// Multi-transaction replay engine: applies finalized L6 outcomes in order,
/// building inventory lots and emitting realized PnL on disposals.
#[derive(Debug, Default)]
pub struct LotReplayEngine {
    realized: Vec<RealizationEvent>,
    lot_counter: u64,
}

impl LotReplayEngine {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Realization events accumulated across all applied reports, in order.
    #[must_use]
    pub fn realized_events(&self) -> &[RealizationEvent] {
        &self.realized
    }

    /// Total realized PnL across all disposals so far, if any were valued.
    #[must_use]
    pub fn total_realized_pnl(&self) -> Option<FixedPointAmount> {
        self.realized_pnl_where(|_| true)
    }

    /// Realized PnL for a single subject (wallet), summed across its disposals.
    #[must_use]
    pub fn realized_pnl_for(&self, subject: alloy_primitives::Address) -> Option<FixedPointAmount> {
        self.realized_pnl_where(|event| event.subject == subject)
    }

    fn realized_pnl_where(
        &self,
        keep: impl Fn(&RealizationEvent) -> bool,
    ) -> Option<FixedPointAmount> {
        let mut total: Option<FixedPointAmount> = None;
        for event in self.realized.iter().filter(|event| keep(event)) {
            if let Some(pnl) = &event.realized_pnl {
                total = sum_amount(total, pnl.clone());
            }
        }
        total
    }
}

/// A `ReportSource` over an in-memory queue of records, oldest first.
#[derive(Debug, Default)]
pub struct VecReportSource {
    records: std::collections::VecDeque<ReplayRecord>,
}

impl VecReportSource {
    #[must_use]
    pub fn new(records: Vec<ReplayRecord>) -> Self {
        Self {
            records: records.into(),
        }
    }
}

impl crate::position_accounting::replay::ReportSource for VecReportSource {
    fn next_report(&mut self) -> Option<ReplayRecord> {
        self.records.pop_front()
    }
}

/// Replay every report from `source` through `engine` into `store`, taking a
/// reorg checkpoint after each block. Returns the final replay cursor, if any
/// reports were applied.
pub fn replay_all(
    engine: &mut LotReplayEngine,
    store: &mut dyn PositionStore,
    policy: &AccountingPolicy,
    source: &mut dyn crate::position_accounting::replay::ReportSource,
) -> Result<Option<ReplayCursor>, ReplayError> {
    let mut last = None;
    while let Some(record) = source.next_report() {
        let cursor = engine.apply_report(store, policy, &record)?;
        store.checkpoint(cursor.block_number);
        last = Some(cursor);
    }
    Ok(last)
}

impl ReplayEngine for LotReplayEngine {
    fn apply_report(
        &mut self,
        store: &mut dyn PositionStore,
        policy: &AccountingPolicy,
        record: &ReplayRecord,
    ) -> Result<ReplayCursor, ReplayError> {
        let map_store = |error: StoreError| ReplayError::Store(format!("{error:?}"));

        let mut report_events: Vec<RealizationEvent> = Vec::new();
        for priced in &record.outcome.priced_deltas {
            let delta = &priced.inventory_delta;
            if delta.quantity.is_zero() {
                continue;
            }
            let subject = AccountingSubject {
                chain_id: record.chain_id,
                address: delta.subject,
            };
            let mut account = store
                .inventory_account(&subject, delta.asset)
                .map_err(map_store)?
                .unwrap_or_else(|| InventoryAccount {
                    subject: subject.clone(),
                    asset: delta.asset,
                    balance: U256::ZERO,
                    open_lots: Vec::new(),
                });

            if delta.signed_quantity > I256::ZERO {
                self.lot_counter += 1;
                account.open_lots.push(InventoryLot {
                    id: format!("{}:{}", record.report_hash, self.lot_counter),
                    subject: delta.subject,
                    asset: delta.asset,
                    quantity_remaining: delta.quantity,
                    // The inflow's USD value is its acquisition cost basis.
                    acquisition_cost: priced.quote_value.clone(),
                    acquisition_block: record.block_number,
                    acquisition_report_hash: record.report_hash.clone(),
                });
                account.balance = account.balance.saturating_add(delta.quantity);
            } else if delta.signed_quantity < I256::ZERO {
                let event = dispose(
                    &mut account,
                    delta.quantity,
                    priced.quote_value.as_ref(),
                    policy.lot_selection,
                    &record.report_hash,
                    record.block_number,
                );
                account.balance = account.balance.saturating_sub(delta.quantity);
                report_events.push(event);
            }

            store.upsert_inventory_account(account).map_err(map_store)?;
        }

        // Protocol positions. Inventory above tracks fungible balances; this
        // tracks what those balances were *put into* — supplied collateral,
        // debt, LP principal — which inventory alone cannot express.
        apply_position_deltas(store, record)?;

        if !report_events.is_empty() {
            store
                .record_realization_events(&report_events)
                .map_err(map_store)?;
            self.realized.extend(report_events);
        }

        let cursor = ReplayCursor {
            chain_id: record.chain_id,
            block_number: record.block_number,
            block_hash: record.block_hash,
            tx_index: record.tx_index,
            report_hash: record.report_hash.clone(),
            policy_id: policy.policy_id.clone(),
        };
        store.put_replay_cursor(cursor.clone()).map_err(map_store)?;
        Ok(cursor)
    }
}

/// Fold a report's position deltas into the durable position ledger.
///
/// Sign convention comes straight from L6: quantities are signed from the
/// position's perspective, so a supply is positive and a withdrawal negative on
/// the asset side, while a borrow is positive and a repayment negative on the
/// debt side. This function only accumulates; it does not reinterpret.
///
/// Position kinds L6 declines to attribute quantities to — liquidations, flash
/// loan envelopes, NFT inventory — arrive with empty delta lists and are
/// therefore skipped here without a special case.
fn apply_position_deltas(
    store: &mut dyn PositionStore,
    record: &ReplayRecord,
) -> Result<(), ReplayError> {
    use paralens_txn::l6_economic::position_delta::PositionKind;

    let map_store = |error: StoreError| ReplayError::Store(format!("{error:?}"));

    for delta in &record.outcome.position_deltas {
        let kind = match delta.key.kind {
            PositionKind::LendingPosition => PositionAccountKind::Lending,
            PositionKind::LpPosition => PositionAccountKind::Lp,
            PositionKind::DebtPosition => PositionAccountKind::Debt,
            PositionKind::BridgeReceivable => PositionAccountKind::BridgeReceivable,
            _ => continue,
        };
        let Some(address) = delta.subject.or(record.outcome.subject) else {
            continue;
        };
        let subject = AccountingSubject {
            chain_id: record.chain_id,
            address,
        };
        // Protocols with no sub-venue collapse to the zero key, which keeps the
        // primary key total without inventing an identifier.
        let venue = delta.venue.unwrap_or(B256::ZERO);

        let entries: Vec<(LaneId, I256)> = match kind {
            PositionAccountKind::Debt => delta
                .debt_deltas
                .iter()
                .map(|entry| (entry.asset, entry.signed_quantity))
                .collect(),
            _ => delta
                .asset_deltas
                .iter()
                .map(|entry| (entry.asset, entry.signed_quantity))
                .collect(),
        };

        for (asset, signed) in entries {
            if signed.is_zero() {
                continue;
            }
            let mut account = store
                .position_account(&subject, venue, kind, asset)
                .map_err(map_store)?
                .unwrap_or_else(|| PositionAccount::empty(subject.clone(), venue, kind, asset));
            account.apply_signed(signed);
            store.upsert_position_account(account).map_err(map_store)?;
        }
    }
    Ok(())
}

/// Dispose `quantity` of an asset, matching open lots per `selection`, and
/// return the realization event (proceeds, cost basis, realized PnL).
fn dispose(
    account: &mut InventoryAccount,
    quantity: U256,
    proceeds_value: Option<&FixedPointAmount>,
    selection: LotSelectionMethod,
    report_hash: &str,
    block_number: u64,
) -> RealizationEvent {
    if matches!(selection, LotSelectionMethod::WeightedAverageCost) {
        collapse_to_pool(account);
    }
    // FIFO/SpecificIdentification consume oldest-first; LIFO newest-first.
    let lifo = matches!(selection, LotSelectionMethod::Lifo);
    let (cost_basis, matched) = consume_lots(&mut account.open_lots, quantity, lifo);

    let proceeds = proceeds_value.map(magnitude);
    let realized_pnl = match (&proceeds, &cost_basis) {
        (Some(p), Some(c)) => Some(add_fixed_point(p.clone(), &negate(c))),
        _ => None,
    };
    RealizationEvent {
        disposal_report_hash: report_hash.to_owned(),
        disposal_block: block_number,
        subject: account.subject.address,
        asset: account.asset,
        quantity,
        matched_lots: matched,
        proceeds,
        cost_basis,
        realized_pnl,
    }
}

/// Collapse all open lots into a single weighted-average pool lot.
fn collapse_to_pool(account: &mut InventoryAccount) {
    if account.open_lots.len() <= 1 {
        return;
    }
    let mut total_qty = U256::ZERO;
    let mut total_cost: Option<FixedPointAmount> = None;
    let earliest_block = account
        .open_lots
        .iter()
        .map(|lot| lot.acquisition_block)
        .min()
        .unwrap_or(0);
    for lot in &account.open_lots {
        total_qty = total_qty.saturating_add(lot.quantity_remaining);
        if let Some(cost) = &lot.acquisition_cost {
            total_cost = sum_amount(total_cost, cost.clone());
        }
    }
    let subject = account.open_lots[0].subject;
    account.open_lots = vec![InventoryLot {
        id: format!("wac-pool:{:?}", account.asset),
        subject,
        asset: account.asset,
        quantity_remaining: total_qty,
        acquisition_cost: total_cost,
        acquisition_block: earliest_block,
        acquisition_report_hash: "wac-pool".to_owned(),
    }];
}

/// Consume `quantity` from `lots` (front-first, or back-first when `lifo`),
/// splitting each lot's cost proportionally. Returns the matched cost basis and
/// the ids of lots touched. Unmatched remainder (disposing more than held)
/// simply contributes no cost basis.
fn consume_lots(
    lots: &mut Vec<InventoryLot>,
    quantity: U256,
    lifo: bool,
) -> (Option<FixedPointAmount>, Vec<String>) {
    let mut remaining = quantity;
    let mut cost_basis: Option<FixedPointAmount> = None;
    let mut matched = Vec::new();

    while !remaining.is_zero() {
        let index = if lifo {
            match lots.len().checked_sub(1) {
                Some(index) => index,
                None => break,
            }
        } else if lots.is_empty() {
            break;
        } else {
            0
        };

        let lot = &mut lots[index];
        let take = remaining.min(lot.quantity_remaining);
        if let Some(cost) = lot.acquisition_cost.clone() {
            let consumed = split_cost(&cost, take, lot.quantity_remaining);
            cost_basis = sum_amount(cost_basis, consumed.clone());
            lot.acquisition_cost = Some(add_fixed_point(cost, &negate(&consumed)));
        }
        lot.quantity_remaining = lot.quantity_remaining.saturating_sub(take);
        remaining = remaining.saturating_sub(take);
        matched.push(lot.id.clone());
        if lot.quantity_remaining.is_zero() {
            lots.remove(index);
        }
    }

    (cost_basis, matched)
}

// ---------------------------------------------------------------------------
// Reorg handling
// ---------------------------------------------------------------------------

/// Reorg handler backed by store checkpoints. On a reorg it rewinds the store
/// to the last checkpoint at or before the new head's fork block; the caller
/// then re-applies the canonical reports from there.
#[derive(Debug, Default, Clone, Copy)]
pub struct CheckpointReorgHandler;

impl ReorgHandler for CheckpointReorgHandler {
    fn plan_reorg(
        &self,
        store: &dyn PositionStore,
        new_head_parent: alloy_primitives::B256,
    ) -> Result<Option<ReorgPlan>, ReplayError> {
        let Some(cursor) = store
            .replay_cursor()
            .map_err(|error| ReplayError::Store(format!("{error:?}")))?
        else {
            return Ok(None);
        };
        // The applied head already builds on this parent — nothing to undo.
        if cursor.block_hash == new_head_parent {
            return Ok(None);
        }
        Ok(Some(ReorgPlan {
            common_ancestor: cursor.clone(),
            reverted_blocks: vec![cursor.block_hash],
            // Re-apply from the block before the diverged head.
            replay_from_block: cursor.block_number.saturating_sub(1),
        }))
    }

    fn rollback_to_common_ancestor(
        &self,
        store: &mut dyn PositionStore,
        plan: &ReorgPlan,
    ) -> Result<(), ReplayError> {
        store
            .rewind_to_block(plan.replay_from_block)
            .map_err(|error| ReplayError::Store(format!("{error:?}")))?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Mark-to-market unrealized PnL
// ---------------------------------------------------------------------------

/// Unrealized PnL of an inventory account at a valuation snapshot:
/// `market_value(open lots) - sum(remaining acquisition cost)`. `None` when the
/// asset has no price in the snapshot.
#[must_use]
pub fn unrealized_pnl_for_account(
    account: &InventoryAccount,
    snapshot: &ValuationSnapshot,
) -> Option<FixedPointAmount> {
    let price = snapshot.prices.get(&account.asset)?;
    let mut market: Option<FixedPointAmount> = None;
    let mut cost: Option<FixedPointAmount> = None;
    for lot in &account.open_lots {
        market = sum_amount(market, market_value(lot.quantity_remaining, price));
        if let Some(lot_cost) = &lot.acquisition_cost {
            cost = sum_amount(cost, lot_cost.clone());
        }
    }
    let market = market?;
    let cost = cost.unwrap_or_else(|| zero(market.scale));
    Some(add_fixed_point(market, &negate(&cost)))
}

/// The **sellable** market value of an account's open lots — the raw mark
/// discounted by the [`haircut`](crate::position_accounting::haircut) for the
/// price's trust tier and pool liquidity. This is what a holding could plausibly
/// be *realized* for, not its paper mark; the product/smart-money layer should
/// value holdings with this to avoid phantom value from thin/manipulated pools.
/// `None` when the asset has no price in the snapshot.
#[must_use]
pub fn sellable_market_value_for_account(
    account: &InventoryAccount,
    snapshot: &ValuationSnapshot,
) -> Option<FixedPointAmount> {
    let price = snapshot.prices.get(&account.asset)?;
    let bps = crate::position_accounting::haircut::price_haircut_bps(price);
    let mut market: Option<FixedPointAmount> = None;
    for lot in &account.open_lots {
        let raw = market_value(lot.quantity_remaining, price);
        market = sum_amount(
            market,
            crate::position_accounting::haircut::apply_bps(&raw, bps),
        );
    }
    market
}

/// Unrealized PnL of an inventory account using the **sellable** (haircut) market
/// value: `sellable_market_value(open lots) - sum(remaining acquisition cost)`.
/// Cost basis is never haircut — only the mark. `None` when the asset is unpriced.
#[must_use]
pub fn unrealized_pnl_for_account_sellable(
    account: &InventoryAccount,
    snapshot: &ValuationSnapshot,
) -> Option<FixedPointAmount> {
    let market = sellable_market_value_for_account(account, snapshot)?;
    let mut cost: Option<FixedPointAmount> = None;
    for lot in &account.open_lots {
        if let Some(lot_cost) = &lot.acquisition_cost {
            cost = sum_amount(cost, lot_cost.clone());
        }
    }
    let cost = cost.unwrap_or_else(|| zero(market.scale));
    Some(add_fixed_point(market, &negate(&cost)))
}

/// Total unrealized PnL for a subject across every inventory account it holds in
/// `store`, marked against `snapshot`. Accounts whose asset has no price in the
/// snapshot contribute nothing. Returns `None` if the subject holds no priced
/// open inventory.
#[must_use]
pub fn unrealized_pnl_for_subject(
    store: &dyn PositionStore,
    subject: &AccountingSubject,
    snapshot: &ValuationSnapshot,
) -> Option<FixedPointAmount> {
    let accounts = store.inventory_accounts(subject).ok()?;
    let mut total: Option<FixedPointAmount> = None;
    for account in &accounts {
        if let Some(value) = unrealized_pnl_for_account(account, snapshot) {
            total = sum_amount(total, value);
        }
    }
    total
}

/// Total **sellable** unrealized PnL for a subject across every inventory account
/// it holds in `store`, marked against `snapshot` with the per-price liquidity
/// haircut applied to the mark (never to cost). This is the figure the
/// smart-money / leaderboard layer must rank on — raw [`unrealized_pnl_for_subject`]
/// would let phantom value from thin or manipulated pools inflate a wallet's
/// standing. Returns `None` if the subject holds no priced open inventory.
#[must_use]
pub fn unrealized_pnl_for_subject_sellable(
    store: &dyn PositionStore,
    subject: &AccountingSubject,
    snapshot: &ValuationSnapshot,
) -> Option<FixedPointAmount> {
    let accounts = store.inventory_accounts(subject).ok()?;
    let mut total: Option<FixedPointAmount> = None;
    for account in &accounts {
        if let Some(value) = unrealized_pnl_for_account_sellable(account, snapshot) {
            total = sum_amount(total, value);
        }
    }
    total
}

/// Unrealized PnL for an account, packaged as an [`UnrealizedPnl`] keyed by the
/// account's asset lane.
#[must_use]
pub fn unrealized_pnl_event(
    account: &InventoryAccount,
    snapshot: &ValuationSnapshot,
) -> Option<UnrealizedPnl> {
    let value = unrealized_pnl_for_account(account, snapshot)?;
    Some(UnrealizedPnl {
        subject: account.subject.address,
        position_key: account.asset,
        value,
        snapshot_id: snapshot.snapshot_id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Address, B256};
    use paralens_txn::l2_ledger::tvfg::AssetKind;
    use paralens_txn::l6_economic::delta::{InventoryDelta, InventoryDirection};
    use paralens_txn::l6_economic::outcome::{
        PricedDelta, TransactionEconomicOutcome, TransactionOutcomeKind,
    };
    use paralens_txn::l6_economic::policy::{EconomicPolicy, PriceConfidence};

    const CHAIN: u64 = 1;

    fn lane(byte: u8) -> LaneId {
        B256::repeat_byte(byte)
    }

    /// Whole US dollars as a scale-8 fixed-point amount (e.g. `usd(15)` = $15.00).
    fn usd(dollars: i64) -> FixedPointAmount {
        FixedPointAmount {
            value: I256::try_from(dollars * 100_000_000).unwrap(),
            scale: 8,
        }
    }

    /// A single priced delta: `signed` units of `asset` for `subject`, valued at
    /// `value_usd` (signed: + for inflow, - for outflow), 0-decimal asset.
    fn priced(subject: Address, asset: LaneId, signed: i64, value_usd: i64) -> PricedDelta {
        let signed_q = I256::try_from(signed).unwrap();
        PricedDelta {
            inventory_delta: InventoryDelta {
                subject,
                node_id: 0,
                scope_id: None,
                asset,
                asset_kind: AssetKind::Erc20,
                quantity: U256::from(signed.unsigned_abs()),
                signed_quantity: signed_q,
                direction: if signed >= 0 {
                    InventoryDirection::Inflow
                } else {
                    InventoryDirection::Outflow
                },
                edge_ids: Vec::new(),
                evidence: Vec::new(),
            },
            quote_asset: lane(0xff),
            unit_price: usd(value_usd / signed.max(1)),
            quote_value: Some(usd(value_usd)),
            price_source_id: "test".into(),
            price_snapshot_id: "test".into(),
            price_confidence: PriceConfidence::High,
        }
    }

    fn record(block: u64, deltas: Vec<PricedDelta>) -> ReplayRecord {
        ReplayRecord {
            chain_id: CHAIN,
            block_number: block,
            block_hash: B256::repeat_byte(block as u8),
            tx_index: 0,
            report_hash: format!("report-{block}"),
            outcome: TransactionEconomicOutcome {
                kind: TransactionOutcomeKind::ValueAndPositionDeltas,
                subject: Some(
                    deltas
                        .first()
                        .map(|d| d.inventory_delta.subject)
                        .unwrap_or_default(),
                ),
                inventory_deltas: deltas.iter().map(|d| d.inventory_delta.clone()).collect(),
                position_deltas: Vec::new(),
                structural_profit: Vec::new(),
                costs: Vec::new(),
                priced_deltas: deltas,
                realized_pnl: Vec::new(),
                unsupported_accounting_claims: Vec::new(),
                refusals: Vec::new(),
                policy: EconomicPolicy::default(),
            },
        }
    }

    /// A report carrying only position deltas — no inventory movement — so the
    /// position ledger can be exercised in isolation.
    pub fn position_record(
        block: u64,
        subject: Address,
        venue: B256,
        kind: paralens_txn::l6_economic::position_delta::PositionKind,
        asset: LaneId,
        signed: i64,
    ) -> ReplayRecord {
        use paralens_txn::l6_economic::position_delta::{
            AssetDelta, DebtDelta, PositionEffect, PositionKey, PositionSource,
        };

        let quantity = I256::try_from(signed).unwrap();
        let is_debt = matches!(
            kind,
            paralens_txn::l6_economic::position_delta::PositionKind::DebtPosition
        );
        let delta = paralens_txn::l6_economic::position_delta::PositionDelta {
            subject: Some(subject),
            key: PositionKey {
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
            report_hash: format!("position-report-{block}"),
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

    /// Default policy for tests that do not exercise lot selection.
    pub fn policy_for_tests() -> AccountingPolicy {
        policy(LotSelectionMethod::Fifo)
    }

    fn policy(method: LotSelectionMethod) -> AccountingPolicy {
        AccountingPolicy {
            policy_id: "test-policy".into(),
            lot_selection: method,
            mark_policy: crate::position_accounting::policy::MarkPolicy::MarkToMarket,
        }
    }

    #[test]
    fn fifo_realized_pnl_matches_oldest_lot_first() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);

        // Buy 10 @ $1 (=$10), then 10 @ $2 (=$20).
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, 10, 20)]),
            )
            .unwrap();
        // Sell 10 for $30 — FIFO matches the $1 lot, cost basis $10, PnL +$20.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(3, vec![priced(actor, token, -10, -30)]),
            )
            .unwrap();

        let pnl = engine.total_realized_pnl().expect("realized");
        assert_eq!(pnl, usd(20));
        // 10 units remain (the $2 lot).
        let subject = AccountingSubject {
            chain_id: CHAIN,
            address: actor,
        };
        assert_eq!(store.balance_of(&subject, token), U256::from(10u8));
    }

    #[test]
    fn lifo_realized_pnl_matches_newest_lot_first() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Lifo);

        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, 10, 20)]),
            )
            .unwrap();
        // Sell 10 for $30 — LIFO matches the $2 lot, cost basis $20, PnL +$10.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(3, vec![priced(actor, token, -10, -30)]),
            )
            .unwrap();

        assert_eq!(engine.total_realized_pnl().unwrap(), usd(10));
    }

    #[test]
    fn weighted_average_cost_blends_lots() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::WeightedAverageCost);

        // Buy 10 @ $1 and 10 @ $3 => avg $2/unit. Sell 10 for $30 => basis $20, PnL +$10.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, 10, 30)]),
            )
            .unwrap();
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(3, vec![priced(actor, token, -10, -30)]),
            )
            .unwrap();

        assert_eq!(engine.total_realized_pnl().unwrap(), usd(10));
    }

    #[test]
    fn unrealized_pnl_marks_open_lots_to_market() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);
        // Buy 10 @ $1 = $10 cost.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();

        let subject = AccountingSubject {
            chain_id: CHAIN,
            address: actor,
        };
        let account = store.inventory_account(&subject, token).unwrap().unwrap();
        // Mark at $2.50/unit (0-decimal asset): market $25, cost $10, unrealized +$15.
        let snapshot = ValuationSnapshot {
            snapshot_id: "snap-1".into(),
            chain_id: CHAIN,
            block_number: 5,
            prices: BTreeMap::from([(
                token,
                PinnedPrice {
                    asset: token,
                    quote_asset: lane(0xff),
                    asset_decimals: 0,
                    // $2.50 per whole unit at scale 8.
                    price: FixedPointAmount {
                        value: I256::try_from(250_000_000i64).unwrap(),
                        scale: 8,
                    },
                    source_id: "test".into(),
                    as_of_block: 5,
                    confidence: PriceConfidence::High,
                    liquidity_usd: None,
                },
            )]),
        };
        let unrealized = unrealized_pnl_for_account(&account, &snapshot).unwrap();
        assert_eq!(unrealized, usd(15));
    }

    #[test]
    fn sellable_mark_haircuts_thin_pools_but_not_anchors() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);
        // Buy 10 @ $1 = $10 cost.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        let subject = AccountingSubject {
            chain_id: CHAIN,
            address: actor,
        };
        let account = store.inventory_account(&subject, token).unwrap().unwrap();

        // Mark at $2.50/unit (0-decimal): raw market $25, raw unrealized +$15.
        let snap = |confidence: PriceConfidence, liquidity_usd: Option<u64>| ValuationSnapshot {
            snapshot_id: "s".into(),
            chain_id: CHAIN,
            block_number: 5,
            prices: BTreeMap::from([(
                token,
                PinnedPrice {
                    asset: token,
                    quote_asset: lane(0xff),
                    asset_decimals: 0,
                    price: FixedPointAmount {
                        value: I256::try_from(250_000_000i64).unwrap(),
                        scale: 8,
                    },
                    source_id: "test".into(),
                    as_of_block: 5,
                    confidence,
                    liquidity_usd,
                },
            )]),
        };

        // Authoritative anchor: sellable value == raw mark, unrealized unchanged.
        let hi = snap(PriceConfidence::High, None);
        assert_eq!(
            sellable_market_value_for_account(&account, &hi).unwrap(),
            usd(25)
        );
        assert_eq!(
            unrealized_pnl_for_account_sellable(&account, &hi).unwrap(),
            unrealized_pnl_for_account(&account, &hi).unwrap(),
        );

        // Thin, low-confidence pool: mark discounted to 5% (500 bps). The paper
        // +$15 gain collapses to a loss once we account for sellability.
        let lo = snap(PriceConfidence::Low, Some(1_000));
        assert_eq!(
            sellable_market_value_for_account(&account, &lo).unwrap(),
            crate::position_accounting::haircut::apply_bps(&usd(25), 500),
        );
        let sellable = unrealized_pnl_for_account_sellable(&account, &lo).unwrap();
        assert!(
            sellable.value < I256::ZERO,
            "phantom gain from a thin pool must be suppressed"
        );
        assert!(
            sellable.value < unrealized_pnl_for_account(&account, &lo).unwrap().value,
            "sellable unrealized must be below the raw mark"
        );
    }

    #[test]
    fn replay_all_drives_a_report_source_and_accumulates_pnl() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);
        let mut source = VecReportSource::new(vec![
            record(1, vec![priced(actor, token, 10, 10)]),
            record(2, vec![priced(actor, token, -10, -25)]),
        ]);
        let cursor = replay_all(&mut engine, &mut store, &pol, &mut source)
            .unwrap()
            .expect("applied reports");
        assert_eq!(cursor.block_number, 2);
        // Bought $10, sold $25 => realized +$15.
        assert_eq!(engine.total_realized_pnl().unwrap(), usd(15));
    }

    #[test]
    fn pnl_is_scoped_per_subject() {
        let alice = Address::repeat_byte(0x11);
        let bob = Address::repeat_byte(0x22);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);

        // Alice buys 10 @ $10 then sells for $30 (+$20). Bob buys 10 @ $10 and holds.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(alice, token, 10, 10)]),
            )
            .unwrap();
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(bob, token, 10, 10)]),
            )
            .unwrap();
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(3, vec![priced(alice, token, -10, -30)]),
            )
            .unwrap();

        assert_eq!(engine.realized_pnl_for(alice), Some(usd(20)));
        assert_eq!(engine.realized_pnl_for(bob), None);

        // Mark at $2/unit: Bob's 10 units cost $10, now worth $20 => +$10 unrealized.
        let snapshot = ValuationSnapshot {
            snapshot_id: "snap".into(),
            chain_id: CHAIN,
            block_number: 9,
            prices: BTreeMap::from([(
                token,
                PinnedPrice {
                    asset: token,
                    quote_asset: lane(0xff),
                    asset_decimals: 0,
                    price: FixedPointAmount {
                        value: I256::try_from(200_000_000i64).unwrap(),
                        scale: 8,
                    },
                    source_id: "test".into(),
                    as_of_block: 9,
                    confidence: PriceConfidence::High,
                    liquidity_usd: None,
                },
            )]),
        };
        let bob_subject = AccountingSubject {
            chain_id: CHAIN,
            address: bob,
        };
        assert_eq!(
            unrealized_pnl_for_subject(&store, &bob_subject, &snapshot),
            Some(usd(10))
        );
    }

    #[test]
    fn reorg_handler_rolls_back_through_the_trait() {
        use crate::position_accounting::reorg::ReorgHandler as _;
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let subject = AccountingSubject {
            chain_id: CHAIN,
            address: actor,
        };
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);

        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        store.checkpoint(1);
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, 5, 5)]),
            )
            .unwrap();
        store.checkpoint(2);

        let handler = CheckpointReorgHandler;
        // A new head whose parent differs from the applied head triggers a plan.
        let plan = handler
            .plan_reorg(&store, B256::repeat_byte(0xee))
            .unwrap()
            .expect("reorg plan");
        handler
            .rollback_to_common_ancestor(&mut store, &plan)
            .unwrap();
        assert_eq!(store.balance_of(&subject, token), U256::from(10u8));
    }

    #[test]
    fn realization_events_are_recorded_in_store_and_rewound_with_checkpoints() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);

        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        store.checkpoint(1);
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, -10, -25)]),
            )
            .unwrap();
        store.checkpoint(2);

        // The disposal's event is durable in the store, stamped with its block,
        // and matches what the engine accumulated.
        assert_eq!(store.realization_events().len(), 1);
        assert_eq!(store.realization_events(), engine.realized_events());
        assert_eq!(store.realization_events()[0].disposal_block, 2);

        // Re-applying the same report replaces its events instead of duplicating.
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, -10, -25)]),
            )
            .unwrap();
        assert_eq!(store.realization_events().len(), 1);

        // Rewinding past the disposal drops its event with the block state.
        store.rewind_to_block(1).unwrap();
        assert!(store.realization_events().is_empty());
    }

    #[test]
    fn reorg_rewind_restores_prior_block_state() {
        let actor = Address::repeat_byte(0x11);
        let token = lane(0xaa);
        let subject = AccountingSubject {
            chain_id: CHAIN,
            address: actor,
        };
        let mut store = InMemoryPositionStore::new();
        let mut engine = LotReplayEngine::new();
        let pol = policy(LotSelectionMethod::Fifo);

        engine
            .apply_report(
                &mut store,
                &pol,
                &record(1, vec![priced(actor, token, 10, 10)]),
            )
            .unwrap();
        store.checkpoint(1);
        engine
            .apply_report(
                &mut store,
                &pol,
                &record(2, vec![priced(actor, token, 5, 5)]),
            )
            .unwrap();
        store.checkpoint(2);
        assert_eq!(store.balance_of(&subject, token), U256::from(15u8));

        // Reorg drops block 2.
        let cursor = store
            .rewind_to_block(1)
            .unwrap()
            .expect("cursor at block 1");
        assert_eq!(cursor.block_number, 1);
        assert_eq!(store.balance_of(&subject, token), U256::from(10u8));
    }
}

#[cfg(test)]
mod position_ledger_tests {
    use super::tests::*;
    use super::*;
    use alloy_primitives::{Address, B256};
    use paralens_txn::l6_economic::position_delta::PositionKind;

    fn subject(address: Address) -> AccountingSubject {
        AccountingSubject {
            chain_id: 1,
            address,
        }
    }

    fn apply(store: &mut InMemoryPositionStore, record: &ReplayRecord) {
        let mut engine = LotReplayEngine::new();
        engine
            .apply_report(store, &policy_for_tests(), record)
            .expect("apply");
    }

    #[test]
    fn supplies_and_withdrawals_accumulate_on_the_asset_side() {
        let actor = Address::repeat_byte(0x21);
        let market = B256::repeat_byte(0x01);
        let asset = B256::repeat_byte(0xaa);
        let mut store = InMemoryPositionStore::new();

        apply(
            &mut store,
            &position_record(
                1,
                actor,
                market,
                PositionKind::LendingPosition,
                asset,
                1_000,
            ),
        );
        apply(
            &mut store,
            &position_record(2, actor, market, PositionKind::LendingPosition, asset, 500),
        );
        apply(
            &mut store,
            &position_record(3, actor, market, PositionKind::LendingPosition, asset, -300),
        );

        let accounts = store.position_accounts(&subject(actor)).expect("read");
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].balance, U256::from(1_200u64));
        assert_eq!(accounts[0].kind, PositionAccountKind::Lending);
        assert_eq!(accounts[0].key, market);
    }

    #[test]
    fn debt_is_tracked_separately_from_supply() {
        // The loop this product exists to measure: supply and borrow in the
        // same market must not net against each other.
        let actor = Address::repeat_byte(0x22);
        let market = B256::repeat_byte(0x02);
        let asset = B256::repeat_byte(0xbb);
        let mut store = InMemoryPositionStore::new();

        apply(
            &mut store,
            &position_record(
                1,
                actor,
                market,
                PositionKind::LendingPosition,
                asset,
                10_000,
            ),
        );
        apply(
            &mut store,
            &position_record(2, actor, market, PositionKind::DebtPosition, asset, 9_000),
        );

        let accounts = store.position_accounts(&subject(actor)).expect("read");
        assert_eq!(accounts.len(), 2, "supply and debt are distinct accounts");
        let supply = accounts
            .iter()
            .find(|a| a.kind == PositionAccountKind::Lending)
            .expect("supply");
        let debt = accounts
            .iter()
            .find(|a| a.kind == PositionAccountKind::Debt)
            .expect("debt");
        assert_eq!(supply.balance, U256::from(10_000u64));
        assert_eq!(debt.balance, U256::from(9_000u64));
    }

    #[test]
    fn two_markets_do_not_collapse_into_one_balance() {
        // Without the venue key this is the bug: one address in two Morpho
        // markets would read as a single position.
        let actor = Address::repeat_byte(0x23);
        let asset = B256::repeat_byte(0xcc);
        let mut store = InMemoryPositionStore::new();

        apply(
            &mut store,
            &position_record(
                1,
                actor,
                B256::repeat_byte(0x11),
                PositionKind::LendingPosition,
                asset,
                700,
            ),
        );
        apply(
            &mut store,
            &position_record(
                2,
                actor,
                B256::repeat_byte(0x22),
                PositionKind::LendingPosition,
                asset,
                300,
            ),
        );

        let accounts = store.position_accounts(&subject(actor)).expect("read");
        assert_eq!(accounts.len(), 2);
        assert!(accounts.iter().any(|a| a.balance == U256::from(700u64)));
        assert!(accounts.iter().any(|a| a.balance == U256::from(300u64)));
    }

    #[test]
    fn withdrawing_more_than_held_saturates_at_zero() {
        // A wrapped U256 would read as astronomically large and poison every
        // downstream ratio; zero is at least obviously wrong.
        let actor = Address::repeat_byte(0x24);
        let market = B256::repeat_byte(0x03);
        let asset = B256::repeat_byte(0xdd);
        let mut store = InMemoryPositionStore::new();

        apply(
            &mut store,
            &position_record(1, actor, market, PositionKind::LendingPosition, asset, 100),
        );
        apply(
            &mut store,
            &position_record(2, actor, market, PositionKind::LendingPosition, asset, -500),
        );

        let accounts = store.position_accounts(&subject(actor)).expect("read");
        assert_eq!(accounts[0].balance, U256::ZERO);
    }

    #[test]
    fn re_applying_a_report_accumulates_so_the_cursor_is_the_guard() {
        // Deliberately pinned rather than assumed: applying a report twice
        // applies its deltas twice, exactly as the inventory path re-opens
        // lots. Nothing inside the ledger deduplicates, so the replay cursor is
        // the only thing standing between a retry and a corrupted balance.
        let actor = Address::repeat_byte(0x25);
        let market = B256::repeat_byte(0x04);
        let asset = B256::repeat_byte(0xee);
        let mut store = InMemoryPositionStore::new();

        let record = position_record(1, actor, market, PositionKind::LendingPosition, asset, 400);
        apply(&mut store, &record);
        let once = store.position_accounts(&subject(actor)).expect("read")[0].balance;

        apply(&mut store, &record);
        let twice = store.position_accounts(&subject(actor)).expect("read")[0].balance;
        assert_eq!(once, U256::from(400u64));
        assert_eq!(twice, U256::from(800u64));
    }

    #[test]
    fn unattributable_position_kinds_are_skipped() {
        let actor = Address::repeat_byte(0x26);
        let market = B256::repeat_byte(0x05);
        let asset = B256::repeat_byte(0xff);
        let mut store = InMemoryPositionStore::new();

        apply(
            &mut store,
            &position_record(1, actor, market, PositionKind::Liquidation, asset, 1_000),
        );
        assert!(store
            .position_accounts(&subject(actor))
            .expect("read")
            .is_empty());
    }
}
