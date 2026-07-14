//! ParaLens wallet-analytics layer — the top of the transaction → wallet stack.
//!
//! Given per-transaction analysis from the `paralens` core engine, this crate
//! aggregates activity for a single address into behavioral intelligence:
//! archetypes, MEV signals, episodes, intent sequences, per-tx KPIs, and the
//! wallet report/intel projections. It is an aggregation layer over the core
//! engine, not a parallel engine — it performs no classification of its own.
pub mod classify;
pub mod discovery;
pub mod presentation;
