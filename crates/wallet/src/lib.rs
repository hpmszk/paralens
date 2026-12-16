//! ParaLens wallet-intelligence layer — the middle of the transaction → wallet →
//! protocol stack.
//!
//! Given per-transaction analysis from the `paralens` core engine, this crate
//! aggregates activity for a single address: FIFO position accounting and PnL
//! (with sellability haircuts), reconciliation of computed balances against
//! on-chain truth, durable persistence of outcomes/replay state, and the wallet
//! report/intel projections.

// Brought back from the archived engine as-is; see paralens-txn for why.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]
pub mod classify;
pub mod discovery;
pub mod persistence;
pub mod position_accounting;
pub mod presentation;
pub mod reconciliation;
pub mod sink;
pub mod smart_money;
pub mod wallet_engine;
