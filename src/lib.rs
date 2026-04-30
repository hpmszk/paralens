//! Paralens reconstruction foundation.
//!
//! Public surface: transaction hash -> deterministic canonical transfers.

pub mod enrichment;
pub mod execution_graph;
pub mod profile;
pub mod reconstruction;
pub mod motifs;

pub use reconstruction::{
    process_transaction, process_transaction_full, AssetId, ChainId, ChainProvider,
    ChainnodesProvider, ExecutionOutcome, GasAccounting, ReconstructionError, ReconstructionOutput,
    Transfer,
};
