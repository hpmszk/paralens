//! Getting chain data into the fact store (`docs/architecture/extraction.md`).
//!
//! - [`source`]: the [`Source`] trait every data source implements, the
//!   chain-identity check (I10) and retries.
//! - [`rpc`]: JSON-RPC (`eth_getBlockByNumber`, `eth_getBlockReceipts`, and
//!   `trace_block` where the endpoint traces).
//! - [`hypersync`]: Envio HyperSync, the Phase 0 bulk source with traces.
//! - [`bigquery`]: contract deployments from BigQuery's public Ethereum data.
//! - [`cryo`]: import of cryo Parquet output (Phase 1, from our own node).
//! - [`backfill`]: whole finalized partitions, resumable.
//! - [`follow`]: the tip follower, with reorg handling and finalization.

pub mod backfill;
pub mod bigquery;
pub mod cryo;
pub mod derive;
pub mod follow;
pub mod hypersync;
pub mod rpc;
pub mod source;

pub use source::{check_chain, with_retry, Heads, Source, SourceError};
