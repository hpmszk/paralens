use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AttributionError {
    #[error("empty call tree")]
    EmptyCallTree,
    #[error("log count mismatch: attributed={attributed} receipt={receipt}")]
    LogCountMismatch { attributed: usize, receipt: usize },
    #[error("log mismatch at receipt position {at}")]
    LogMismatch { at: usize },
    #[error("orphaned log frame index: {frame_index}")]
    OrphanedLogFrame { frame_index: usize },
    #[error("invalid frame parent: frame_index={frame_index} parent_index={parent_index}")]
    InvalidFrameParent {
        frame_index: usize,
        parent_index: usize,
    },
    #[error("duplicate attributed log_index: {log_index}")]
    DuplicateLogIndex { log_index: u32 },
    #[error("delegatecall log address mismatch at receipt log_index {at}")]
    DelegatecallAddressMismatch { at: u32 },
    #[error("create log address mismatch at receipt log_index {at}")]
    CreateAddressMismatch { at: u32 },
}
