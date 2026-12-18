//! Transaction intelligence: the L0 to L6 engine.
//!
//! Given a transaction hash, it rebuilds what moved (L1 evidence, L2 value-flow
//! ledger, L3 structure) and says what it means (L4 motifs, L5 composition,
//! L6 economic outcome). Start at [`analysis`].

// Brought back from the archived engine (archive/paralens-txn-engine) as-is.
// These two are design lints: the layer functions take many inputs by intent,
// and splitting their signatures is a refactor, not a fix.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod aave;
pub mod analysis;
pub mod datastore;
pub mod discovery;
pub mod economic_valuation;
pub mod enrichment;
pub mod l1_evidence;
pub mod l2_ledger;
pub mod l3_structure;
pub mod l4_meaning;
pub mod l5_composition;
pub mod l6_economic;
pub mod morpho;
pub mod presentation;
pub mod pricing;
pub mod profile;
pub mod reconstruction;
pub mod registry;
pub mod wallet_query;
pub use datastore::{data_dir_from_env, DataStore, DEFAULT_DATA_DIR};
pub use reconstruction::{
    process_transaction, process_transaction_full, AssetId, ChainId, ChainProvider,
    ChainnodesProvider, ExecutionOutcome, FixtureProvider, GasAccounting, ReconstructionError,
    ReconstructionOutput,
};
