//! Transaction-local Value Flow Graph (TVFG): raw transfer spine + gross flow stats + multi-role labels.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, I256, U256};
use serde::{Deserialize, Serialize};

use crate::enrichment::{ChainSpecTag, TransferRef};

pub type NodeId = u32;
pub type EdgeId = u32;
/// Canonical asset lane (`keccak256(chain_id ‖ asset_wire)`).
pub type LaneId = alloy_primitives::B256;

/// Economic classification of a lane — **not** the same as cryptographic `LaneId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AssetKind {
    Native,
    WrappedNative,
    Erc20,
    /// ERC-721 / ERC-1155 / other non-fungible-ish lanes.
    Synthetic,
}

/// Observable edge semantics (protocol-agnostic; Swap* / Fee reserved for future deterministic rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EdgeKind {
    Transfer,
    Wrap,
    Unwrap,
    SwapIn,
    SwapOut,
    Fee,
}

/// Per-lane gross flow attributable to sealed L1 ledger parties (`Edge::from` / `Edge::to`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStats {
    pub inflow: U256,
    pub outflow: U256,
    pub counterparties: BTreeSet<NodeId>,
}

impl Default for FlowStats {
    fn default() -> Self {
        Self {
            inflow: U256::ZERO,
            outflow: U256::ZERO,
            counterparties: BTreeSet::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionValueFlow {
    pub nodes: BTreeMap<NodeId, Node>,
    pub edges: Vec<Edge>,
    pub by_address: BTreeMap<Address, NodeId>,
    pub by_transfer_ref: BTreeMap<TransferRef, EdgeId>,
    /// Mirrored [`Node::roles`] for batch consumers.
    pub roles: BTreeMap<NodeId, BTreeSet<Role>>,
    pub identities: BTreeMap<NodeId, IdentityKind>,
    pub mint_source_node_id: NodeId,
    pub burn_sink_node_id: NodeId,
    pub actor: NodeId,
    pub operator: Option<NodeId>,
    pub gas_payer: NodeId,
    pub total_minted: BTreeMap<LaneId, U256>,
    pub total_burned: BTreeMap<LaneId, U256>,
    pub identity_annotations: Vec<IdentityAnnotation>,
    pub builder_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    /// Address keyed in `by_address` — equals sealed L1 **ledger party** for this node's economic seat.
    pub canonical_address: Address,
    pub roles: BTreeSet<Role>,
    /// Signed net Δ per lane (conservation bookkeeping).
    pub delta: BTreeMap<LaneId, I256>,
    /// Unsigned gross ingress / egress plus distinct peer nodes per lane — supports counterparty cues with zero net.
    pub flow_stats: BTreeMap<LaneId, FlowStats>,
    pub outbound_edges: BTreeSet<EdgeId>,
    pub inbound_edges: BTreeSet<EdgeId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: LaneId,
    pub asset_kind: AssetKind,
    pub edge_kind: EdgeKind,
    pub amount: U256,
    pub frame_index: usize,
    pub mint: bool,
    pub burn: bool,
    pub transfer_ref: TransferRef,
    pub chain_spec_tags: Vec<ChainSpecTag>,
    /// EVM delegation / emitting-frame storage owner from L2 (audit only — **not** substituted into `from`/`to`).
    pub evm_storage_host: Address,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum Role {
    Identity,
    Actor,
    Counterparty,
    Source,
    Sink,
    Conduit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentityKind {
    WrappedNative,
    NotIdentity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityAnnotation {
    pub wrapper_node: NodeId,
    pub kind: IdentityKind,
    pub native_lane: LaneId,
    pub wrapped_lane: LaneId,
    pub gross_amount: U256,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxContext {
    pub tx_from: Address,
    pub tx_to: Option<Address>,
    pub chain_id: u64,
    pub is_eip4337: bool,
    pub aa_sender: Option<Address>,
    pub aa_paymaster: Option<Address>,
}
