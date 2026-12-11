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
    #[error("frame/trace length mismatch: frames={frames} traces={traces}")]
    FrameTraceLengthMismatch { frames: usize, traces: usize },
    #[error("frame/trace identity mismatch at frame_index={frame_index}")]
    FrameTraceIdentityMismatch { frame_index: usize },
    #[error("L0 inputs could not be content-addressed: {0}")]
    InputIdentity(String),
}
