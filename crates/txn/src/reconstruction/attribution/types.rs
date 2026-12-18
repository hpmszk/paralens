use alloy_primitives::{Address, B256, U256};

use crate::reconstruction::trace_rpc::ProviderId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum CallType {
    Call,
    StaticCall,
    DelegateCall,
    CallCode,
    Create,
    Create2,
    SelfDestruct,
    TopLevel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionFrame {
    pub frame_index: usize,
    pub parent_index: Option<usize>,
    pub trace_address: Vec<u32>,
    pub child_ordinal: u32,
    pub depth: u16,
    pub call_type: CallType,
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub sighash: Option<[u8; 4]>,
    pub gas_used: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributedLog {
    pub log_index: u32,
    pub frame_index: usize,
    pub address: Address,
    pub topics: Vec<B256>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributedTransfer {
    pub frame_index: usize,
    pub from: Address,
    pub to: Address,
    pub value: U256,
    pub kind: TransferKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    CallValue,
    SelfDestruct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataQuality {
    Canonical,
    Degraded,
    ValidationRequired,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributedTransaction {
    pub tx_hash: B256,
    pub provider_id: ProviderId,
    pub frames: Vec<ExecutionFrame>,
    pub attributed_logs: Vec<AttributedLog>,
    pub attributed_transfers: Vec<AttributedTransfer>,
    pub data_quality: DataQuality,
}
