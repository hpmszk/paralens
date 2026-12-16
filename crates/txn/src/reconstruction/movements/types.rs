//! Layer 1: Structural reconstruction.
//!
//! **Failed transactions:** Reverted transactions (receipt status ≠ 1) produce no movements.
//! This matches EVM semantics (revert rolls back all state) and institutional analytics (only
//! executed transfers are counted).
//!
//! **Execution order:** Movements are merged from tx value, canonical frame traces (DFS order),
//! and receipt logs already attributed to their emitting frame — see [`crate::reconstruction::movements::timeline`].
//! `execution_index` is a dense causal rank after that merge, not raw ingest order.
//!
//! Selfdestruct / force-ETH: traces with `trace_type` `selfdestruct` or `suicide` and non-zero
//! value produce one movement (from → to, NativeEth) when the trace provides a recipient (`to`).
//! See engine_tests::selfdestruct_trace.
use super::timeline;
use crate::reconstruction::attribution::AttributedTransaction;
use crate::reconstruction::boundary::RawTransaction;
use alloy_primitives::{Address, U256};

/// EVM receipt status: 1 = success, 0 = reverted. Only successful txs produce movements.
pub(crate) const TX_STATUS_SUCCESS: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetId {
    NativeEth,
    Erc20(Address),
    /// ERC721: collection address and token_id.
    Nft(Address, U256),
    /// ERC1155: contract address and token id (amount is in Movement.amount).
    Erc1155(Address, U256),
}

/// High-level provenance for debugging / timeline visualization (log vs tx/trace native).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, PartialOrd, Ord, Hash,
)]
pub enum MovementSource {
    /// Tx value or a trace row (native leg, block reward).
    Trace,
    /// ERC-20 / ERC-721 / ERC-1155 log-derived movement.
    Log,
}

impl From<MovementOrigin> for MovementSource {
    fn from(o: MovementOrigin) -> Self {
        match o {
            MovementOrigin::Erc20TransferLog
            | MovementOrigin::Erc721TransferLog
            | MovementOrigin::Erc1155TransferLog => MovementSource::Log,
            MovementOrigin::TxValue | MovementOrigin::TraceCall | MovementOrigin::BlockReward => {
                MovementSource::Trace
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementOrigin {
    TxValue,
    TraceCall,
    /// Block or uncle reward trace (`reward` action).
    BlockReward,
    Erc20TransferLog,
    Erc721TransferLog,
    Erc1155TransferLog,
}

impl MovementOrigin {
    pub(crate) fn to_u8(self) -> u8 {
        match self {
            MovementOrigin::TxValue => 0,
            MovementOrigin::TraceCall => 1,
            MovementOrigin::BlockReward => 2,
            MovementOrigin::Erc20TransferLog => 3,
            MovementOrigin::Erc721TransferLog => 4,
            MovementOrigin::Erc1155TransferLog => 5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    pub movement_id: u64,
    pub from: Address,
    pub to: Address,
    pub asset: AssetId,
    pub amount: U256,
    /// Dense causal rank after trace+log merge (0..N-1).
    pub execution_index: u32,
    /// the contract that is currently executing when the transfer happens
    pub execution_caller: Address,
    pub call_depth: u16,
    pub origin: MovementOrigin,
    /// Receipt `log_index` when this movement came from a log; `None` for tx value / trace.
    pub log_index: Option<u32>,
    /// Index into `RawTransaction.traces` for the row that produced this movement (debug / evidence).
    /// Not used in `movement_id` hashing (path bytes are used instead for stability).
    pub trace_raw_index: Option<u32>,
    /// Pre-order DFS frame index from Geth `callTracer + withLog` attribution.
    pub frame_index: Option<usize>,
    /// Debug: whether this movement came from a receipt log or from tx value / trace.
    pub movement_source: MovementSource,
    /// Depth of the canonical frame (`trace_address.len()`), or `0` for tx value / unanchored logs.
    pub host_trace_depth: u32,
    /// Emitting frame's canonical `trace_address`. Empty for top-level tx value or unanchored logs.
    pub origin_trace: Vec<u32>,
    /// True when the movement could not be tied to a canonical frame.
    pub origin_uncertain: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonEconomicReason {
    SelfTransfer,
    ZeroAmount,
    /// Settlement Transfer already represented by a V4 synthetic movement.
    V4SettlementDuplicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonEconomicMovement {
    pub movement: Movement,
    pub reason: NonEconomicReason,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Movements {
    pub economic: Vec<Movement>,
    pub non_economic: Vec<NonEconomicMovement>,
}

pub(crate) const ERC20_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa,
    0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];

/// ERC1155 TransferSingle(address,address,address,uint256,uint256) — keccak256 of event sig.
pub(crate) const ERC1155_TRANSFER_SINGLE_TOPIC0: [u8; 32] = [
    0xc3, 0xcd, 0xa7, 0x20, 0x27, 0x3e, 0x15, 0xe3, 0xe8, 0xc2, 0xeb, 0x16, 0x45, 0x79, 0x03, 0x69,
    0xe7, 0xbc, 0x82, 0x82, 0x93, 0x9d, 0x8a, 0xc1, 0x17, 0x74, 0x3e, 0x7d, 0x25, 0x0e, 0xe4, 0xf2,
];

/// WETH9-style `Deposit(address indexed dst, uint256 wad)` — keccak256("Deposit(address,uint256)").
/// Mint path when wrapping native ETH; there is no `Transfer` log.
pub(crate) const WETH_DEPOSIT_TOPIC0: [u8; 32] = [
    0xe1, 0xff, 0xfc, 0xc4, 0x92, 0x3d, 0x04, 0xb5, 0x59, 0xf4, 0xd2, 0x9a, 0x8b, 0xfc, 0x6c, 0xda,
    0x04, 0xeb, 0x5b, 0x0d, 0x3c, 0x46, 0x07, 0x51, 0xc2, 0x40, 0x2c, 0x5c, 0x5c, 0xc9, 0x10, 0x9c,
];

/// WETH9-style `Withdrawal(address indexed src, uint256 wad)` — keccak256("Withdrawal(address,uint256)").
/// Burn path when unwrapping to native ETH; there is no `Transfer` log.
pub(crate) const WETH_WITHDRAWAL_TOPIC0: [u8; 32] = [
    0x7f, 0xcf, 0x53, 0x2c, 0x15, 0xf0, 0xa6, 0xdb, 0x0b, 0xd6, 0xd0, 0xe0, 0x38, 0xbe, 0xa7, 0x1d,
    0x30, 0xd8, 0x08, 0xc7, 0xd9, 0x8c, 0xb3, 0xbf, 0x72, 0x68, 0xa9, 0x5b, 0xf5, 0x08, 0x1b, 0x65,
];

pub(crate) fn encode_asset_wire(asset: &AssetId) -> Vec<u8> {
    let mut v = Vec::with_capacity(53);
    match asset {
        AssetId::NativeEth => v.push(0),
        AssetId::Erc20(a) => {
            v.push(1);
            v.extend_from_slice(a.as_slice());
        }
        AssetId::Nft(a, id) => {
            v.push(2);
            v.extend_from_slice(a.as_slice());
            v.extend_from_slice(&id.to_be_bytes::<32>());
        }
        AssetId::Erc1155(a, id) => {
            v.push(3);
            v.extend_from_slice(a.as_slice());
            v.extend_from_slice(&id.to_be_bytes::<32>());
        }
    }
    v
}

pub fn reconstruct_movements(
    raw: &RawTransaction,
    attribution: &AttributedTransaction,
) -> Vec<Movement> {
    timeline::rebuild_movements(raw, Some(attribution), true)
}

// Gas is never a movement in this engine; it is metadata only (see engine::gas_accounting).
