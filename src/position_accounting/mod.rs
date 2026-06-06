//! Future multi-transaction position accounting engine contracts.
//!
//! This module is intentionally downstream of ParaLens Core. It consumes
//! finalized L6 `TransactionEconomicOutcome` artifacts and owns inventory lots,
//! position state, realized PnL, unrealized PnL, deterministic replay, and
//! reorg handling.

pub mod event;
pub mod lot;
pub mod policy;
pub mod reorg;
pub mod replay;
pub mod state;
pub mod storage;
pub mod valuation;

pub use event::{AccountingEvent, AccountingEventKind, RealizationEvent};
pub use lot::{DebtLot, InventoryLot, LotId};
pub use policy::{AccountingPolicy, LotSelectionMethod, MarkPolicy};
pub use reorg::{ReorgHandler, ReorgPlan};
pub use replay::{ReplayCursor, ReplayEngine, ReplayError, ReportSource};
pub use state::{AccountingSubject, InventoryAccount, PositionAccount, PositionAccountKind};
pub use storage::{PositionStore, StoreError};
pub use valuation::{UnrealizedPnl, ValuationSnapshot, ValuationSnapshotProvider};
