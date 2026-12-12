//! Chain data layer: fetch, normalize and store raw EVM chain data.
//!
//! This is the one piece of the archived ParaLens transaction engine carried
//! onto the new main, because indexing the whole chain starts here:
//!
//! * [`ingestion`] — the [`ingestion::ChainProvider`] seam and its providers:
//!   HyperSync for bulk history, Chainnodes/JSON-RPC for single transactions
//!   and prestate diffs, and an offline fixture provider.
//! * [`trace_rpc`] — call-trace clients and normalization into a nested call tree
//!   (`callTracer` trees and flat Parity-style traces both land in
//!   [`trace_rpc::NormalizedCallFrame`]).
//! * [`datastore`] — content-keyed storage of raw data as Parquet chunks on the
//!   local disk or object storage (S3, R2, Supabase).
//! * [`wallet_query`] — HyperSync query builders for an address's history.
//!
//! Interpretation of the data (what a transaction *means*) is not here; that
//! was the archived engine's job.

#![forbid(unsafe_code)]

pub mod boundary;
pub mod datastore;
pub mod error;
pub mod ingestion;
pub(crate) mod log_host;
pub mod trace_rpc;
pub mod types;
pub mod wallet_query;

pub use error::ReconstructionError;
pub use ingestion::{ChainId, ChainProvider};
