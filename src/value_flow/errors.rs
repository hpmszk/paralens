use alloy_primitives::Address;

use crate::enrichment::TransferRef;

#[derive(Debug, thiserror::Error)]
pub enum TvfgBuildError {
    #[error("AA transaction detected but aa_sender is None")]
    AaMissingSender,

    #[error("Address {0:?} referenced in TxContext could not be bound to any TVFG node")]
    AddressNotInGraph(Address),

    #[error("Invariant violation in phase {phase}: {message}")]
    InvariantViolation { phase: u8, message: String },

    #[error("Duplicate TransferRef {0:?} in input transfers")]
    DuplicateTransferRef(TransferRef),

    #[error("Transfer amount overflow during delta aggregation at ref {0:?}")]
    DeltaOverflow(TransferRef),

    #[error("Gross inflow/outflow aggregate overflow aggregating lanes at node id {0}")]
    GrossFlowAggregateOverflow(u32),

    #[error(
        "signed amount propagation failed for TransferRef {:?} (payload does not fit I256 semantics)",
        .0
    )]
    AmountNotRepresentableAsI256(TransferRef),
}
