//! Call-tree attribution: `callTracer + withLog` -> canonical execution frames.

pub mod attribute;
pub mod error;
pub mod flatten;
pub mod reconcile;
pub mod types;
pub mod validate;

pub use attribute::{attribute_from_call_tree, attribute_from_call_tree_with_context};
pub use error::AttributionError;
pub use flatten::flatten_call_tree;
pub use reconcile::reconcile_attributed_logs_to_receipt;
pub use types::{
    AttributedLog, AttributedTransaction, AttributedTransfer, CallType, DataQuality,
    ExecutionFrame, TransferKind,
};
pub use validate::validate_attribution;
