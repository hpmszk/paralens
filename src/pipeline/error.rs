use thiserror::Error;

use crate::attribution::AttributionError;
use crate::tracing::TraceError;

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error(transparent)]
    Trace(#[from] TraceError),
    #[error(transparent)]
    Attribution(#[from] AttributionError),
    #[error("truth-path attribution failed validation: {0}")]
    Validation(AttributionError),
    #[error("trace unavailable")]
    Unavailable,
}
