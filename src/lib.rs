//! Paralens: deterministic behavioral facts from on-chain activity.
//!
//! This library enriches wallet transactions with canonical behavior classes (CBCs)
//! using HyperSync data. Each CBC is emitted with a proof object (e.g. `assets_in`,
//! `assets_out`, `net_deltas`) so outputs are replayable and verifiable.

pub mod cbc;
pub mod derived;
pub mod enrich;
pub mod format;
pub mod infura;
pub mod run;
pub mod wallet_query;

pub use cbc::{CanonicalBehaviorClass, CbcProof, ClassifiedCbc};
pub use format::pretty_json;
