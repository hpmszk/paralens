//! Layer 5 — Strategy classification (topology-based).
//!
//! Converts FlowState (L3) + PrimitiveSet (L4) into a deterministic structural and algebraic
//! classification. Protocol agnostic, router invariant, ABI and price independent.
//!
//! Does **not** detect staking, bridges, MEV, liquidations, or intent; those belong to Layer 6.
//!
//! **Transaction classification root:** Before Layer 5, a pre-classification filter routes
//! transactions with no transfers and no primitives to `SystemOperation`; only economic txs
//! reach strategy classification. See `transaction_class` and `classify_transaction`.

mod classification;
mod detector;
mod outcome;
mod supply;
mod topology;
mod transaction_class;

pub use classification::{
    OutcomeKind, StrategyClassification, StrategyContext, StructuralRegime, SupplyEffect,
    TopologyKind,
};
pub use detector::classify;
pub use transaction_class::{
    classify_system, classify_transaction, compute_metadata, is_system_operation,
    SystemOperationKind, TransactionClass, TransactionMetadata, TxContext,
};
pub use topology::collapsed_exchange_count;
