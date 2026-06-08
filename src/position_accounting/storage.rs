//! Storage boundary for stateful accounting.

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
}
