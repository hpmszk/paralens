//! Deterministic execution reconstruction: transaction hash -> canonical transfers.

pub mod attribution;
pub mod boundary;
pub mod cache;
pub mod error;
pub mod gas_accounting;
pub mod ingestion;
pub mod movements;
pub mod outcome;
pub mod pipeline;
pub mod trace_rpc;

use std::collections::BTreeMap;

use alloy_primitives::B256;

pub use boundary::{
    sort_logs_by_index, sort_traces_depth_first, BoundaryError, RawBlockMeta, RawLog, RawTrace,
    RawTransaction,
};
pub use error::ReconstructionError;
pub use gas_accounting::GasAccounting;
pub use ingestion::{ChainId, ChainProvider, ChainnodesProvider, FixtureProvider};
pub use movements::{
    canonicalize_movements, reconstruct_movements, split_economic_movements, AssetId, Movement,
    MovementOrigin, MovementSource, Movements, NonEconomicMovement, NonEconomicReason,
};
pub use outcome::ExecutionOutcome;

use attribution::{
    attribute_from_call_tree_with_context, reconcile_attributed_logs_to_receipt,
    validate_attribution, AttributedTransaction,
};
use trace_rpc::normalize::NormalizedCallFrame;
use trace_rpc::synthesize_raw_traces;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconstructionOutput {
    pub outcome: ExecutionOutcome,
    pub gas: GasAccounting,
    pub movements: Movements,
    /// Block containing this transaction (from ingestion).
    pub block_number: u64,
    /// V4 pool currency pairs resolved from swap() calldata in the trace tree.
    pub v4_currencies: BTreeMap<B256, movements::v4::V4PoolCurrencies>,
    /// Reverted Morpho Blue liquidation call decoded from calldata, when the tx
    /// failed before emitting logs.
    pub reverted_morpho_liquidation: Option<crate::morpho::RevertedLiquidationCall>,
    /// Content id of the L0 inputs exactly as the provider served them: the
    /// transaction and its normalized trace, canonicalized. Everything from L1
    /// to L6 is a pure function of these, so this id plus the engine version,
    /// registry snapshot and price snapshot pins down a report completely.
    pub input_id: String,
}

pub async fn process_transaction<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
) -> Result<Vec<Movement>, ReconstructionError> {
    Ok(process_transaction_full(provider, tx_hash)
        .await?
        .0
        .movements
        .economic)
}

pub async fn process_transaction_full<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
) -> Result<(ReconstructionOutput, AttributedTransaction), ReconstructionError> {
    let raw = provider.fetch_transaction(tx_hash).await?;
    process_raw_transaction(provider, raw).await
}

/// Content id of a transaction's L0 inputs, `(tx, trace)`, as served.
///
/// # Errors
/// [`ReconstructionError::InputIdentity`] when the inputs cannot be
/// canonicalized (they always can for well-formed provider output).
pub fn l0_input_id(
    raw: &RawTransaction,
    trace: &NormalizedCallFrame,
) -> Result<String, ReconstructionError> {
    paralens_verify::content_id(&(raw, trace))
        .map(|id| id.to_string())
        .map_err(|error| ReconstructionError::InputIdentity(error.to_string()))
}

pub async fn process_raw_transaction<P: ChainProvider>(
    provider: &P,
    mut raw: RawTransaction,
) -> Result<(ReconstructionOutput, AttributedTransaction), ReconstructionError> {
    let outcome = if raw.status == movements::TX_STATUS_SUCCESS {
        ExecutionOutcome::Success {
            gas_used: raw.gas_used,
        }
    } else {
        ExecutionOutcome::Reverted {
            gas_used: raw.gas_used,
        }
    };
    let gas = GasAccounting::from_tx(raw.gas_used, raw.effective_gas_price, raw.base_fee);

    let root = provider.fetch_trace(raw.hash).await?;
    // Identity of the inputs, taken before anything below rewrites them.
    let input_id = l0_input_id(&raw, &root)?;
    raw.traces = synthesize_raw_traces(&root);
    let v4_currencies = movements::v4::resolve_currencies_from_call_tree(&root);
    let reverted_morpho_liquidation = matches!(outcome, ExecutionOutcome::Reverted { .. })
        .then(|| crate::morpho::decode_reverted_liquidation_call(&root))
        .flatten();
    let mut attribution =
        attribute_from_call_tree_with_context(raw.hash, provider.provider_id(), &root);
    validate_frame_trace_identity(&attribution, &raw.traces)?;
    reconcile_attributed_logs_to_receipt(&mut attribution, &raw.logs)?;
    validate_attribution(&raw.logs, &attribution)?;

    let movements = reconstruct_movements(&raw, &attribution);
    let movements = canonicalize_movements(movements);
    let movements = split_economic_movements(movements);

    Ok((
        ReconstructionOutput {
            outcome,
            gas,
            movements,
            block_number: raw.block_number,
            v4_currencies,
            reverted_morpho_liquidation,
            input_id,
        },
        attribution,
    ))
}

fn validate_frame_trace_identity(
    attribution: &AttributedTransaction,
    traces: &[RawTrace],
) -> Result<(), ReconstructionError> {
    if attribution.frames.len() != traces.len() {
        return Err(ReconstructionError::FrameTraceLengthMismatch {
            frames: attribution.frames.len(),
            traces: traces.len(),
        });
    }

    for (idx, (frame, trace)) in attribution.frames.iter().zip(traces).enumerate() {
        let trace_to = trace.to.or(trace.created_address);
        let matches = frame.frame_index == idx
            && trace.frame_index as usize == idx
            && frame.from == trace.from
            && frame.to == trace_to
            && frame.trace_address == trace.trace_address;
        if !matches {
            return Err(ReconstructionError::FrameTraceIdentityMismatch { frame_index: idx });
        }
    }

    Ok(())
}
