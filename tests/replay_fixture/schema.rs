//! JSON schema for replay fixtures. All byte blobs are hex strings (with or without 0x).

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayTx {
    pub hash: String,
    pub block_number: u64,
    pub tx_index: u32,
    pub from: String,
    pub to: Option<String>,
    pub value: String,
    pub gas_used: String,
    pub effective_gas_price: String,
    pub base_fee: Option<String>,
    #[serde(default)]
    pub miner: Option<String>,
    pub status: u8,
    pub logs: Vec<ReplayLog>,
    pub traces: Vec<ReplayTrace>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayLog {
    pub address: String,
    pub topics: Vec<String>,
    pub data: String,
    pub log_index: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayTrace {
    pub from: String,
    pub to: Option<String>,
    pub value: String,
    pub trace_address: Vec<u32>,
    pub error: Option<String>,
    pub trace_type: Option<String>,
    pub call_type: Option<String>,
    pub created_address: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub reward_type: Option<String>,
    #[serde(default)]
    pub refund_address: Option<String>,
    #[serde(default)]
    pub balance: Option<String>,
}
