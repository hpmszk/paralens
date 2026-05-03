use alloy_primitives::{Address,I256, B256,U256};
use std::collections::{BTreeMap,BTreeSet};

use crate::enrichment::TransferRef;

pub type NodeId = u32;
pub type EdgeId = u32;
pub type AssetId = B256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Identity,      // priority 0 (highest)
    Actor,         // priority 1
    Counterparty,  // priority 2
    Source,        // priority 3
    Sink,          // priority 4
    Conduit,       // priority 5 (lowest / default)
}

pub struct Node {
    pub id: NodeId,

    /// Address after delegatecall projection. This is the storage owner, not
    /// the code address for delegatecall targets.
    pub canonical_address: Address,

    pub role: Role,

    /// Signed net delta per asset over the whole transaction.
    /// positive = net receiver, negative = net sender.
    /// Zero entries are pruned (absent key == zero delta).
    pub delta: BTreeMap<AssetId, I256>,

    /// The set of EdgeIds where this node appears as `from`.
    pub outbound_edges: BTreeSet<EdgeId>,

    /// The set of EdgeIds where this node appears as `to`.
    pub inbound_edges: BTreeSet<EdgeId>,
}

pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub asset: AssetId,
    pub amount: U256,

    /// Monotonically increasing execution index from L1. Defines causal order.
    pub frame_index: usize,

    /// True iff raw `from` address was the zero address (supply creation).
    pub mint: bool,

    /// True iff raw `to` address was the zero address (supply destruction).
    pub burn: bool,

    /// Back-link to the originating L1 CanonicalTransfer.
    pub transfer_ref: TransferRef,
}
pub struct TransactionValueGraph {
    pub nodes: BTreeMap<NodeId, Node>,
    pub edges: BTreeMap<EdgeId, Edge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityKind {
    WrappedNative,
    NotIdentity,
}

pub struct IdentityAnnotation {
    pub wrapper_node: NodeId,
    pub kind: IdentityKind,
    /// The native asset being wrapped.
    pub native_asset: AssetId,
    /// The token asset being minted/burned as receipt.
    pub wrapped_asset: AssetId,
    /// Amount that flowed through the wrapper in this tx.
    pub gross_amount: U256,
}

// ── TxContext (fed in from outside) ──────────────────────────────────────────

pub struct TxContext {
    /// The raw tx.from address.
    pub tx_from: Address,
    /// The raw tx.to address (may be None for contract-create txs).
    pub tx_to: Option<Address>,
    /// Chain ID (for AssetId construction).
    pub chain_id: u64,
    /// True iff L2 detected an EIP-4337 EntryPoint call in the top frame.
    pub is_eip4337: bool,
    /// If is_eip4337: the sender from UserOperationEvent.
    pub aa_sender: Option<Address>,
    /// If is_eip4337: the paymaster from UserOperationEvent (zero addr = no paymaster).
    pub aa_paymaster: Option<Address>,
}