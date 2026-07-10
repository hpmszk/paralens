//! Storage boundary for stateful accounting.

use crate::position_accounting::event::RealizationEvent;
use crate::position_accounting::replay::ReplayCursor;
use crate::position_accounting::state::{AccountingSubject, InventoryAccount, PositionAccount};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    NotFound,
    Conflict(String),
    Backend(String),
}

pub trait PositionStore {
    fn replay_cursor(&self) -> Result<Option<ReplayCursor>, StoreError>;
    fn put_replay_cursor(&mut self, cursor: ReplayCursor) -> Result<(), StoreError>;
    fn inventory_accounts(
        &self,
        subject: &AccountingSubject,
    ) -> Result<Vec<InventoryAccount>, StoreError>;
    fn position_accounts(
        &self,
        subject: &AccountingSubject,
    ) -> Result<Vec<PositionAccount>, StoreError>;

    /// Fetch a single inventory account by subject and asset. Default impl
    /// filters [`Self::inventory_accounts`]; stores may override for efficiency.
    fn inventory_account(
        &self,
        subject: &AccountingSubject,
        asset: paralens::l2_ledger::tvfg::LaneId,
    ) -> Result<Option<InventoryAccount>, StoreError> {
        Ok(self
            .inventory_accounts(subject)?
            .into_iter()
            .find(|account| account.asset == asset))
    }

    /// Insert or replace an inventory account (keyed by subject + asset).
    fn upsert_inventory_account(&mut self, account: InventoryAccount) -> Result<(), StoreError>;

    /// Record the realization events emitted while applying one report, so
    /// realized-PnL history survives the run. All events in a call share the
    /// same `disposal_report_hash`; recording the same report twice must
    /// replace, not duplicate. Stores without durable history may leave this
    /// a no-op.
    fn record_realization_events(
        &mut self,
        _events: &[RealizationEvent],
    ) -> Result<(), StoreError> {
        Ok(())
    }

    /// Snapshot current state as a reorg checkpoint for `block_number`. Stores
    /// without reorg support may leave this a no-op.
    fn checkpoint(&mut self, _block_number: u64) {}

    /// Rewind state to the last checkpoint at or before `block_number`, dropping
    /// everything applied after it. Returns the restored cursor. The default
    /// reports that rewind is unsupported.
    fn rewind_to_block(&mut self, _block_number: u64) -> Result<Option<ReplayCursor>, StoreError> {
        Err(StoreError::Backend("rewind not supported".into()))
    }
}
