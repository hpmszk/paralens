//! Reconciliation harness — the keystone of an honest PnL engine.
//!
//! For any wallet at any block, the engine's computed balance for every token
//! must equal the on-chain balance. Continuous reconciliation turns "we think
//! the numbers are right" into "they provably match chain state", and — just as
//! valuably — every mismatch is classified into the concrete edge case the engine
//! is still missing ([`DriftCause`]), so reconciliation failures write the
//! roadmap instead of us guessing at it.
//!
//! Pieces:
//! * [`truth`] — the on-chain ground-truth seam ([`BalanceTruth`]): live archive
//!   RPC, or a map-backed fixture for hermetic tests.
//! * [`lane_map`] — rebuilds the `LaneId → AssetId` mapping needed to resolve a
//!   token address for `balanceOf`.
//! * [`drift`] — compares computed vs truth and classifies the cause.
//! * [`report`] — aggregates drift into a ranked, per-cause backlog.

pub mod drift;
pub mod lane_map;
pub mod registry_class;
pub mod replay;
pub mod report;
pub mod truth;
pub mod wallet_report;

pub use drift::{reconcile, Drift, DriftCause, NullTokenClass, TokenClass};
pub use lane_map::{lane_asset_map, merge_lane_assets};
pub use registry_class::RegistryTokenClass;
pub use replay::{fifo_policy, reconcile_wallet, replay_computed_balances};
pub use report::DriftReport;
pub use truth::{BalanceTruth, FixtureBalanceTruth, RpcBalanceTruth};
pub use wallet_report::{load_wallet_report_csv, resolve_wallet_report_path};
