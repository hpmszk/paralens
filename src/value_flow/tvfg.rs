//! Transaction-local Value Flow Graph (TVFG) — authoritative L3 graph for L4 motif predicates.
#![allow(dead_code)] // `ChainSpecTag` on `Edge` retained for auditing / future predicates.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, I256, U256};
use serde::{Deserialize, Serialize};

use crate::enrichment::{ChainSpecTag, TransferRef};
pub type NodeId = u32;
pub type EdgeId = u32;

/// Canonical asset lane id (movement-class aware).
pub type AssetId = alloy_primitives::B256;

/// Full TVFG artefact emitted by [`crate::value_flow::build_tvfg`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionValueFlow {
    pub nodes: BTreeMap<NodeId, Node>,
    /// All edges, sorted ascending by `(frame_index, edge_id)` after construction (§12.2).
    pub edges: Vec<Edge>,
    pub by_address: BTreeMap<Address, NodeId>,
    pub by_transfer_ref: BTreeMap<TransferRef, EdgeId>,
    pub roles: BTreeMap<NodeId, Role>,
    pub identities: BTreeMap<NodeId, IdentityKind>,
    /// Stable ids for sentinel logical nodes inserted in Phase 1.
    pub mint_source_node_id: NodeId,
    pub burn_sink_node_id: NodeId,
    pub actor: NodeId,
    pub operator: Option<NodeId>,
    pub gas_payer: NodeId,
    pub total_minted: BTreeMap<AssetId, U256>,
    pub total_burned: BTreeMap<AssetId, U256>,
    pub identity_annotations: Vec<IdentityAnnotation>,
    pub builder_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub canonical_address: Address,
    pub role: Role,
    pub delta: BTreeMap<AssetId, I256>,
    pub outbound_edges: BTreeSet<EdgeId>,
    pub inbound_edges: BTreeSet<EdgeId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: AssetId,
    pub amount: U256,
    pub frame_index: usize,
    pub mint: bool,
    pub burn: bool,
    pub transfer_ref: TransferRef,
    /// Tags copied from enrichment for audited identity / AA plumbing (immutable after Phase 1).
    pub chain_spec_tags: Vec<ChainSpecTag>,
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
    pub native_asset: AssetId,
    pub wrapped_asset: AssetId,
    pub gross_amount: U256,
}

/// Transaction-scope metadata threaded from L2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxContext {
    pub tx_from: Address,
    pub tx_to: Option<Address>,
    pub chain_id: u64,
    pub is_eip4337: bool,
    pub aa_sender: Option<Address>,
    pub aa_paymaster: Option<Address>,
}
