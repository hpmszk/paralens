use alloy_primitives::{Address, B256};

pub use crate::reconstruction::attribution::CallType;

use super::ProtocolHints;

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrichedTransfer {
    pub transfer_ref: TransferRef,
    pub frame_index: usize,
    pub call_type: CallType,
    pub caller: Address,
    pub storage_owner: Address,
    pub sighash: Option<[u8; 4]>,
    pub event_signature: Option<B256>,
    pub hints: ProtocolHints,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransferRef(pub usize);

impl TransferRef {

}