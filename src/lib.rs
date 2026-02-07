//! Paralens: deterministic behavioral facts from on-chain activity.
//!
//! This library enriches wallet transactions with canonical behavior classes (CBCs)
//! using HyperSync data.

pub mod cbc;
pub mod derived;
pub mod enrich;
pub mod format;
pub mod infura;
pub mod run;
pub mod wallet_query;
pub mod dag;
pub use cbc::{CanonicalBehaviorClass};
pub use format::pretty_json;
