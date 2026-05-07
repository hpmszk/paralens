#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256, I256, U256};
use serde::{Deserialize, Serialize};

pub type NodeId = u32;
pub type EdgeId = u32;
pub type LaneId = B256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AssetKind {
    Native,
    Erc20,
    Erc721,
    Erc1155,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FlowStats {
    pub inflow: U256,
    pub outflow: U256,
    pub counterparties: BTreeSet<NodeId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TVFG {
    pub nodes: BTreeMap<NodeId, Node>,
    pub edges: Vec<Edge>,
    pub by_address: BTreeMap<Address, NodeId>,
    pub by_movement: BTreeMap<u64, EdgeId>,
    pub mint_source: NodeId,
    pub burn_sink: NodeId,
    pub total_minted: BTreeMap<LaneId, U256>,
    pub total_burned: BTreeMap<LaneId, U256>,
    pub builder_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub address: Address,
    pub delta: BTreeMap<LaneId, I256>,
    pub flow_stats: BTreeMap<LaneId, FlowStats>,
    pub outbound: BTreeSet<EdgeId>,
    pub inbound: BTreeSet<EdgeId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: LaneId,
    pub asset_kind: AssetKind,
    pub amount: U256,
    pub mint: bool,
    pub burn: bool,
    pub provenance: EdgeProvenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeProvenance {
    pub movement_id: u64,
    pub source: crate::reconstruction::MovementSource,
    pub frame_index: Option<usize>,
    pub log_index: Option<u32>,
    pub trace_address: Vec<u32>,
    pub execution_index: u32,
    pub call_depth: u16,
    pub origin_uncertain: bool,
    pub emitter: Option<Address>,
    pub storage_host: Option<Address>,
    pub call_sighash: Option<[u8; 4]>,
    pub trace_raw_index: Option<u32>,
    pub host_trace_depth: u32,
    pub execution_caller: Address,
}
