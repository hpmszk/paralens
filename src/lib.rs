//! Paralens reconstruction foundation.
//!
//! Public surface: transaction hash -> deterministic canonical transfers.

pub mod enrichment;
pub mod l1_evidence;
pub mod l2_ledger;
pub mod l3_structure;
pub mod profile;
pub mod reconstruction;
pub mod value_flow;
pub use reconstruction::{
    process_transaction, process_transaction_full, AssetId, ChainId, ChainProvider,
    ChainnodesProvider, ExecutionOutcome, GasAccounting, ReconstructionError, ReconstructionOutput,
};
