//! Paralens: deterministic behavioral facts from on-chain activity.
//!
//! This library enriches wallet transactions with canonical behavior classes (CBCs)
//! using HyperSync data.


pub mod format;
pub mod run;
pub mod wallet_query;
pub mod dag;
pub mod dag_ts;
pub use format::pretty_json;
