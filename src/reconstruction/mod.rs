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
pub mod route;
pub mod trace_rpc;
pub mod transfers;

use alloy_primitives::B256;

pub use boundary::{
    raw_transaction_from_hypersync, sort_logs_by_index, sort_traces_depth_first, BoundaryError,
    RawBlockMeta, RawLog, RawTrace, RawTransaction,
};
pub use error::ReconstructionError;
pub use gas_accounting::GasAccounting;
pub use ingestion::{ChainId, ChainProvider, HypersyncProvider};
pub use movements::{
    canonicalize_movements, reconstruct_movements, reconstruct_movements_attributed,
    reconstruct_movements_attempted, AssetId, Movement, MovementOrigin, MovementSource,
};
pub use outcome::ExecutionOutcome;
pub use transfers::{canonicalize_transfers, movements_to_transfers, Transfer};

use attribution::{
    attribute_from_call_tree_with_context, reconcile_attributed_logs_to_receipt, validate_attribution,
};
use route::{classify_truth_requirement, TruthRequirement};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconstructionOutput {
    pub outcome: ExecutionOutcome,
    pub gas: GasAccounting,
    pub movements: Vec<Movement>,
    pub transfers: Vec<Transfer>,
}

pub async fn process_transaction<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
) -> Result<Vec<Transfer>, ReconstructionError> {
    Ok(process_transaction_full(provider, tx_hash).await?.transfers)
}

pub async fn process_transaction_full<P: ChainProvider>(
    provider: &P,
    tx_hash: B256,
) -> Result<ReconstructionOutput, ReconstructionError> {
    let raw = provider.fetch_transaction(tx_hash).await?;
    process_raw_transaction(provider, raw).await
}

pub async fn process_raw_transaction<P: ChainProvider>(
    provider: &P,
    raw: RawTransaction,
) -> Result<ReconstructionOutput, ReconstructionError> {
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

    let movements = match classify_truth_requirement(&raw) {
        TruthRequirement::Heuristic => reconstruct_movements(&raw),
        TruthRequirement::Truth => {
            let root = provider.fetch_trace(raw.hash).await?;
            let mut attribution = attribute_from_call_tree_with_context(
                raw.hash,
                provider.provider_id(),
                &root,
            );
            reconcile_attributed_logs_to_receipt(&mut attribution, &raw.logs)?;
            validate_attribution(&raw.logs, &attribution)?;
            reconstruct_movements_attributed(&raw, &attribution)
        }
    };

    let movements = canonicalize_movements(movements);
    let transfers = canonicalize_transfers(movements_to_transfers(&movements, raw.hash));

    Ok(ReconstructionOutput {
        outcome,
        gas,
        movements,
        transfers,
    })
}
