//! Merkl ingestion: the upstream layer.
//!
//! Merkl has already solved incentive -> eligibility -> reward, and publishes
//! the result. Rebuilding that would be wasted effort and, in verify mode,
//! circular. This module fetches it, archives every response verbatim under a
//! content id, and hands the typed rows downstream as [`crate::trust::Claimed`]
//! values.
//!
//! Snapshots are **append-only**. Merkl's roots update every few hours and
//! rewards are republished, so a record is never overwritten: a run pins the
//! exact snapshot ids it consumed, which is what lets it be replayed after the
//! live numbers have moved on.

pub mod reason;
pub mod archive;
pub mod client;
pub mod model;
pub mod rate_limit;
