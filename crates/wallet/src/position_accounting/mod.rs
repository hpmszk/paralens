//! Future multi-transaction position accounting engine contracts.
//!
//! This module is intentionally downstream of ParaLens Core. It consumes
//! finalized L6 `TransactionEconomicOutcome` artifacts and owns inventory lots,
//! position state, realized PnL, unrealized PnL, deterministic replay, and
//! reorg handling.

pub mod engine;
pub mod event;
pub mod haircut;
pub mod lot;
pub mod pg_store;
pub mod policy;
pub mod reorg;
pub mod replay;
pub mod state;
pub mod storage;
pub mod trajectory;
pub mod valuation;

pub use engine::{
    replay_all, sellable_market_value_for_account, unrealized_pnl_event,
    unrealized_pnl_for_account, unrealized_pnl_for_account_sellable, unrealized_pnl_for_subject,
    unrealized_pnl_for_subject_sellable, CheckpointReorgHandler, InMemoryPositionStore,
    LotReplayEngine, VecReportSource,
};
pub use event::{AccountingEvent, AccountingEventKind, RealizationEvent};
pub use haircut::{apply_bps, price_haircut_bps, sellability_bps};
pub use lot::{DebtLot, InventoryLot, LotId};
pub use pg_store::PgPositionStore;
pub use policy::{AccountingPolicy, LotSelectionMethod, MarkPolicy};
pub use reorg::{ReorgHandler, ReorgPlan};
pub use replay::{ReplayCursor, ReplayEngine, ReplayError, ReplayRecord, ReportSource};
pub use state::{AccountingSubject, InventoryAccount, PositionAccount, PositionAccountKind};
pub use storage::{PositionStore, StoreError};
pub use trajectory::{PositionHistory, PositionKey, PositionPoint, PositionTrajectory};
pub use valuation::{UnrealizedPnl, ValuationSnapshot, ValuationSnapshotProvider};
