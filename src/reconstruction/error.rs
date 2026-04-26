use thiserror::Error;

use crate::reconstruction::attribution::AttributionError;
use crate::reconstruction::boundary::BoundaryError;
use crate::reconstruction::trace_rpc::TraceError;

#[derive(Debug, Error)]
pub enum ReconstructionError {
    #[error(transparent)]
    Boundary(#[from] BoundaryError),
    #[error(transparent)]
    Attribution(#[from] AttributionError),
    #[error(transparent)]
    Trace(#[from] TraceError),
    #[error("provider error: {0}")]
    Provider(String),
    #[error("transaction not found: {0:#x}")]
    TransactionNotFound(alloy_primitives::B256),
}
