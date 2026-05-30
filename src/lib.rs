//! Paralens reconstruction foundation.
//!
//! Public surface: transaction hash -> deterministic canonical transfers.

pub mod datastore;
pub mod enrichment;
pub mod l1_evidence;
pub mod l2_ledger;
pub mod l3_structure;
pub mod l4_meaning;
pub mod l5_composition;
pub mod profile;
pub mod reconstruction;
pub mod registry;
pub use datastore::{data_dir_from_env, DataStore, DEFAULT_DATA_DIR};
pub use reconstruction::{
    process_transaction, process_transaction_full, AssetId, ChainId, ChainProvider,
    ChainnodesProvider, ExecutionOutcome, GasAccounting, ReconstructionError, ReconstructionOutput,
};
