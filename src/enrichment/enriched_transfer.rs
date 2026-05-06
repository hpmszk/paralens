use alloy_primitives::{Address, B256, U256};

pub use crate::reconstruction::attribution::CallType;

use crate::reconstruction::{AssetId, MovementSource};

use super::ProtocolHints;

/// Closed, versioned chain-spec tags propagated from L2. L3 consumes these; it does not emit them.
/// Adding a variant is an API-breaking change for this crate (per L3 spec).
#[must_use]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ChainSpecTag {
    WrappedNativeDeposit,
    WrappedNativeWithdraw,
    EntryPointHandleOps,
    MulticallAggregate,
    Permit2SignatureTransfer,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrichedTransfer {
    pub transfer_ref: TransferRef,
    pub movement_id: u64,

    pub frame_index: usize,
    pub execution_index: u32,
    pub call_depth: u16,
    pub log_index: Option<u32>,
    pub trace_raw_index: Option<u32>,
    pub movement_source: MovementSource,
    pub trace_address: Vec<u32>,
    pub origin_uncertain: bool,
    pub call_type: CallType,
    pub caller: Address,
    pub storage_owner: Address,
    pub sighash: Option<[u8; 4]>,
    pub event_signature: Option<B256>,
    pub hints: ProtocolHints,

    // ── L3-visible transfer economics (faithful to sealed L1 movement) ────────
    /// Logged / reconstructed sender address (`Movement.from`).
    pub from: Address,
    /// Logged / reconstructed receiver (`Movement.to`).
    pub to: Address,
    /// Pre-projection counterpart for mint/burn detection (`raw_from`).
    ///
    /// Today this equals [`Self::from`]; retained for delegatecall-era refinements without
    /// changing the L3 input contract.
    pub raw_from: Address,
    pub raw_to: Address,
    /// Canonical L1 asset discriminator (covers ERC‑721 / ERC‑1155 lanes faithfully).
    pub movement_asset: AssetId,
    /// ERC-20 contract or `Address::ZERO` for native/value movements (`movement_asset` is authoritative).
    pub token_address: Address,
    pub amount: U256,
    /// Semantic tags inferred from sighash/events (L2 obligation).
    pub chain_spec_tags: Vec<ChainSpecTag>,
}

#[must_use]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct TransferRef(pub usize);

impl TransferRef {}
