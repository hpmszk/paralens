//! Canonical transfers.
use crate::reconstruction::movements::canonicalize::AssetSortKey;
use crate::reconstruction::movements::{AssetId, Movement, MovementSource};
use alloy_primitives::{Address, B256, U256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub transfer_id: u64,
    pub from: Address,
    pub to: Address,
    pub asset: AssetId,
    pub amount: U256,
    /// Dense causal rank after unified trace+log merge.
    pub execution_index: u32,
    pub call_depth: u16,
    /// Receipt `log_index` for log-sourced transfers.
    pub log_index: Option<u32>,
    /// Source trace row index in `RawTransaction.traces` (evidence only).
    pub trace_raw_index: Option<u32>,
    /// Pre-order DFS frame index from Geth `callTracer + withLog` attribution.
    pub frame_index: Option<usize>,
    pub movement_source: MovementSource,
    pub host_trace_depth: u32,
    pub execution_caller: Address,
    /// Emitting frame's `trace_address` (V3 L1/L3).
    pub origin_trace: Vec<u32>,
    /// Host frame unknown — attachment and causal trace relation may be incomplete.
    pub origin_uncertain: bool,
}

impl Default for Transfer {
    fn default() -> Self {
        Self {
            transfer_id: 0,
            from: Address::ZERO,
            to: Address::ZERO,
            asset: AssetId::NativeEth,
            amount: U256::ZERO,
            execution_index: 0,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            frame_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
            execution_caller: Address::ZERO,
            origin_trace: Vec::new(),
            origin_uncertain: false,
        }
    }
}

pub fn movements_to_transfers(movements: &[Movement], tx_hash: B256) -> Vec<Transfer> {
    let _ = tx_hash;
    movements
        .iter()
        // Self-transfers carry no economic signal and only inflate gross flow metrics.
        .filter(|m| m.from != m.to)
        .map(|m| Transfer {
            transfer_id: m.movement_id,
            from: m.from,
            to: m.to,
            asset: m.asset,
            amount: m.amount,
            execution_index: m.execution_index,
            call_depth: m.call_depth,
            log_index: m.log_index,
            trace_raw_index: m.trace_raw_index,
            frame_index: m.frame_index,
            movement_source: m.movement_source,
            host_trace_depth: m.host_trace_depth,
            execution_caller: m.execution_caller,
            origin_trace: m.origin_trace.clone(),
            origin_uncertain: m.origin_uncertain,
        })
        .collect()
}

pub fn canonicalize_transfers(mut transfers: Vec<Transfer>) -> Vec<Transfer> {
    transfers.retain(|t| !t.amount.is_zero() && t.from != t.to);
    transfers.sort_by_cached_key(|t| {
        (
            t.execution_index,
            t.call_depth,
            t.log_index.unwrap_or(u32::MAX),
            t.trace_raw_index.unwrap_or(u32::MAX),
            t.from.0,
            t.to.0,
            AssetSortKey::from_asset(&t.asset),
            t.amount,
            t.transfer_id,
        )
    });
    transfers
}
