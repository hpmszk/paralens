//! Paralens: production DAG engine and canonical behavior classification.
//!
//! - **dag**: Build asset-flow DAG from transaction, logs, traces.
//! - **ingest**: HyperSync → TxContext (DAG + metadata enrichment).
//! - **classifier**: Canonical behavior classes from TxContext + Metadata.
//! - **delta**: Net balance deltas from DAG edges.
//! - **schema**: Block/transaction/log/trace field enums.

pub mod classifier;
pub mod core;
pub mod dag;
pub mod delta;
pub mod ingest;
pub mod metadata;
pub mod model;
pub mod query;

pub use classifier::{classify_tx, CanonicalClass, ClassificationResult, EvidenceRef};
pub use dag::{build_dag, parse_block_timestamp, Asset, DAG, Edge, EdgeSource, Node};
pub use delta::compute_delta;
pub use ingest::{bundle_from_response, HypersyncTxBundle, TxContextBuilder};
pub use query::{transaction_by_hash_query, traces_for_block_range_query, wallet_enrichment_query};
pub use metadata::{AddressRole, Metadata};
pub use model::{AssetKind, BalanceStep, TxContext, compute_deltas};
