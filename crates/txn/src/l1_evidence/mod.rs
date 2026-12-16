#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use alloy_primitives::{Address, B256, I256, U256};

use crate::reconstruction::attribution::{AttributedLog, AttributedTransaction, ExecutionFrame};
use crate::reconstruction::{Movement, Movements};

pub type MovementId = u64;
pub type FrameIndex = usize;
pub type LogIndex = u32;
pub type NonValueEventId = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceTx {
    pub hash: B256,
    pub from: Address,
    pub to: Option<Address>,
    pub chain_id: u64,
    pub block_number: u64,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum EvidenceRef {
    Movement(MovementId),
    Edge(u32),
    Log(LogIndex),
    Frame(FrameIndex),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueNonValueEvent {
    pub id: NonValueEventId,
    pub log_index: LogIndex,
    pub frame_index: FrameIndex,
    pub emitter: Address,
    pub topic0: Option<alloy_primitives::B256>,
    pub data_len: usize,
    pub evidence: Vec<EvidenceRef>,
}

/// A single account's native ETH balance delta from `prestateTracer` with `diffMode: true`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeBalanceDelta {
    pub address: Address,
    pub pre: U256,
    pub post: U256,
    pub signed_delta: I256,
}

/// Ground-truth balance diffs from `prestateTracer` with `diffMode: true`.
///
/// Keyed by address → native ETH delta. ERC-20 diffs require storage slot
/// interpretation and are deferred to a future phase.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BalanceDiff {
    pub native: BTreeMap<Address, NativeBalanceDelta>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub tx: EvidenceTx,
    pub movements: Movements,
    pub frames: Vec<ExecutionFrame>,
    pub logs: Vec<AttributedLog>,
    pub non_value_events: Vec<OpaqueNonValueEvent>,
    /// Ground-truth balance diffs from `prestateTracer`.
    /// `None` if the prestate trace was not fetched or failed.
    pub balance_diff: Option<BalanceDiff>,
}

impl Evidence {
    #[must_use]
    pub fn from_parts(
        tx: EvidenceTx,
        movements: Movements,
        attribution: &AttributedTransaction,
    ) -> Self {
        let non_value_events =
            build_non_value_events(&movements.economic, &attribution.attributed_logs);
        Self {
            tx,
            movements,
            frames: attribution.frames.clone(),
            logs: attribution.attributed_logs.clone(),
            non_value_events,
            balance_diff: None,
        }
    }
}

fn build_non_value_events(
    economic_movements: &[Movement],
    logs: &[AttributedLog],
) -> Vec<OpaqueNonValueEvent> {
    let movement_log_indices: std::collections::BTreeSet<u32> = economic_movements
        .iter()
        .filter_map(|movement| movement.log_index)
        .collect();

    let mut events: Vec<OpaqueNonValueEvent> = logs
        .iter()
        .filter(|log| !movement_log_indices.contains(&log.log_index))
        .map(|log| OpaqueNonValueEvent {
            id: log.log_index as u64,
            log_index: log.log_index,
            frame_index: log.frame_index,
            emitter: log.address,
            topic0: log.topics.first().copied(),
            data_len: log.data.len(),
            evidence: vec![
                EvidenceRef::Log(log.log_index),
                EvidenceRef::Frame(log.frame_index),
            ],
        })
        .collect();

    events.sort_by_key(|event| (event.log_index, event.id));
    events
}
