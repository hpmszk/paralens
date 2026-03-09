//! Layer 1: Structural reconstruction.
//!
//! **Failed transactions:** Reverted transactions (receipt status ≠ 1) produce no movements.
//! This matches EVM semantics (revert rolls back all state) and institutional analytics (only
//! executed transfers are counted).
//!
//! Selfdestruct / force-ETH: traces with `trace_type` `selfdestruct` or `suicide` and non-zero
//! value produce one movement (from → to, NativeEth) when the trace provides a recipient (`to`).
//! See engine_tests::selfdestruct_trace.
use crate::engine::boundary::RawTransaction;
use crate::engine::hash;
use alloy_primitives::{Address, U256};

/// EVM receipt status: 1 = success, 0 = reverted. Only successful txs produce movements.
const TX_STATUS_SUCCESS: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssetId {
    NativeEth,
    Erc20(Address),
    /// ERC721: collection address and token_id.
    Nft(Address, U256),
    /// ERC1155: contract address and token id (amount is in Movement.amount).
    Erc1155(Address, U256),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementOrigin {
    TxValue,
    TraceCall,
    Erc20TransferLog,
    Erc721TransferLog,
    Erc1155TransferLog,
    GasBurn,
}

#[derive(Clone, Debug)]
pub struct Movement {
    pub movement_id: u64,
    pub from: Address,
    pub to: Address,
    pub asset: AssetId,
    pub amount: U256,
    pub execution_index: u32,
    pub call_depth: u16,
    pub origin: MovementOrigin,
}

const ERC20_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa,
    0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];

/// ERC1155 TransferSingle(address,address,address,uint256,uint256) — keccak256 of event sig.
const ERC1155_TRANSFER_SINGLE_TOPIC0: [u8; 32] = [
    0xc3, 0xcd, 0xa7, 0x20, 0x27, 0x3e, 0x15, 0xe3, 0xe8, 0xc2, 0xeb, 0x16, 0x45, 0x79, 0x03, 0x69,
    0xe7, 0xbc, 0x82, 0x82, 0x93, 0x9d, 0x8a, 0xc1, 0x17, 0x74, 0x3e, 0x7d, 0x25, 0x0e, 0xe4, 0xf2,
];

pub fn reconstruct_movements(raw: &RawTransaction) -> Vec<Movement> {
    if raw.status != TX_STATUS_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let h: [u8; 32] = raw.hash.0;
    let mut idx = 0u32;
    if raw.value > U256::ZERO {
        if let Some(to) = raw.to {
            if !raw.from.is_zero() && !to.is_zero() {
                out.push(Movement {
                    movement_id: hash::movement_id(&h, idx),
                    from: raw.from,
                    to,
                    asset: AssetId::NativeEth,
                    amount: raw.value,
                    execution_index: idx,
                    call_depth: 0,
                    origin: MovementOrigin::TxValue,
                });
                idx += 1;
            }
        }
    }
    for trace in &raw.traces {
        // Root trace (empty trace_address) is normally skipped (tx-value path covers root call).
        // Contract creation has no tx-value path (raw.to is None), so allow root "create" so the value flow is recorded.
        let is_root_create =
            trace.trace_address.is_empty() && trace.trace_type.as_deref() == Some("create");
        if trace.trace_address.is_empty() && !is_root_create {
            continue;
        }
        if trace.value == U256::ZERO || trace.error.is_some() {
            continue;
        }
        if matches!(
            trace.call_type.as_deref(),
            Some("delegatecall") | Some("staticcall")
        ) {
            continue;
        }
        let ok = trace.trace_type.as_deref().map_or(true, |t| {
            matches!(t, "call" | "selfdestruct" | "suicide" | "create")
        });
        if !ok {
            continue;
        }
        let to = trace.to.or(trace.created_address).filter(|a| !a.is_zero());
        let to = match to {
            Some(t) => t,
            None => continue,
        };
        if trace.from.is_zero() && trace.trace_type.as_deref() != Some("create") {
            continue;
        }
        let depth = trace.trace_address.len().min(u16::MAX as usize) as u16;
        out.push(Movement {
            movement_id: hash::movement_id(&h, idx),
            from: trace.from,
            to,
            asset: AssetId::NativeEth,
            amount: trace.value,
            execution_index: idx,
            call_depth: depth,
            origin: MovementOrigin::TraceCall,
        });
        idx += 1;
    }
    for log in &raw.logs {
        if log.topics.len() < 3 {
            continue;
        }
        // ERC1155 TransferSingle(operator, from, to, id, value): 4 topics, data = id (32) + value (32).
        if log.topics[0] == ERC1155_TRANSFER_SINGLE_TOPIC0
            && log.topics.len() >= 4
            && log.data.len() >= 64
        {
            let from = Address::from_slice(&log.topics[2][12..32]);
            let to = Address::from_slice(&log.topics[3][12..32]);
            let token_id = U256::from_be_slice(&log.data[0..32]);
            let amount = U256::from_be_slice(&log.data[32..64]);
            if amount == U256::ZERO {
                continue;
            }
            out.push(Movement {
                movement_id: hash::movement_id(&h, idx),
                from,
                to,
                asset: AssetId::Erc1155(log.address, token_id),
                amount,
                execution_index: idx,
                call_depth: 0,
                origin: MovementOrigin::Erc1155TransferLog,
            });
            idx += 1;
            continue;
        }
        if log.topics[0] != ERC20_TOPIC0 {
            continue;
        }
        let from = Address::from_slice(&log.topics[1][12..32]);
        let to = Address::from_slice(&log.topics[2][12..32]);
        if from.is_zero() && to.is_zero() {
            continue;
        }
        // ERC721: Transfer(address,address,uint256) with 4 topics; tokenId in topics[3].
        if log.topics.len() >= 4 {
            let token_id = U256::from_be_slice(&log.topics[3]);
            out.push(Movement {
                movement_id: hash::movement_id(&h, idx),
                from,
                to,
                asset: AssetId::Nft(log.address, token_id),
                amount: U256::from(1u8),
                execution_index: idx,
                call_depth: 0,
                origin: MovementOrigin::Erc721TransferLog,
            });
            idx += 1;
            continue;
        }
        // ERC20: amount in data.
        let amount = if log.data.len() >= 32 {
            U256::from_be_slice(&log.data[0..32])
        } else {
            U256::ZERO
        };
        if amount == U256::ZERO {
            continue;
        }
        out.push(Movement {
            movement_id: hash::movement_id(&h, idx),
            from,
            to,
            asset: AssetId::Erc20(log.address),
            amount,
            execution_index: idx,
            call_depth: 0,
            origin: MovementOrigin::Erc20TransferLog,
        });
        idx += 1;
    }
    out
}

/// Same as `reconstruct_movements` but does not gate on tx status: returns movements that
/// *would have* occurred if the tx had not reverted. For debugging/analytics only; do not
/// mix with canonical value-flow. Reverted traces (trace.error) are still skipped.
pub fn reconstruct_movements_attempted(raw: &RawTransaction) -> Vec<Movement> {
    let mut out = Vec::new();
    let h: [u8; 32] = raw.hash.0;
    let mut idx = 0u32;
    if raw.value > U256::ZERO {
        if let Some(to) = raw.to {
            if !raw.from.is_zero() && !to.is_zero() {
                out.push(Movement {
                    movement_id: hash::movement_id(&h, idx),
                    from: raw.from,
                    to,
                    asset: AssetId::NativeEth,
                    amount: raw.value,
                    execution_index: idx,
                    call_depth: 0,
                    origin: MovementOrigin::TxValue,
                });
                idx += 1;
            }
        }
    }
    for trace in &raw.traces {
        let is_root_create =
            trace.trace_address.is_empty() && trace.trace_type.as_deref() == Some("create");
        if trace.trace_address.is_empty() && !is_root_create {
            continue;
        }
        if trace.value == U256::ZERO || trace.error.is_some() {
            continue;
        }
        if matches!(
            trace.call_type.as_deref(),
            Some("delegatecall") | Some("staticcall")
        ) {
            continue;
        }
        let ok = trace.trace_type.as_deref().map_or(true, |t| {
            matches!(t, "call" | "selfdestruct" | "suicide" | "create")
        });
        if !ok {
            continue;
        }
        let to = trace.to.or(trace.created_address).filter(|a| !a.is_zero());
        let to = match to {
            Some(t) => t,
            None => continue,
        };
        if trace.from.is_zero() && trace.trace_type.as_deref() != Some("create") {
            continue;
        }
        let depth = trace.trace_address.len().min(u16::MAX as usize) as u16;
        out.push(Movement {
            movement_id: hash::movement_id(&h, idx),
            from: trace.from,
            to,
            asset: AssetId::NativeEth,
            amount: trace.value,
            execution_index: idx,
            call_depth: depth,
            origin: MovementOrigin::TraceCall,
        });
        idx += 1;
    }
    for log in &raw.logs {
        if log.topics.len() < 3 {
            continue;
        }
        if log.topics[0] == ERC1155_TRANSFER_SINGLE_TOPIC0
            && log.topics.len() >= 4
            && log.data.len() >= 64
        {
            let from = Address::from_slice(&log.topics[2][12..32]);
            let to = Address::from_slice(&log.topics[3][12..32]);
            let token_id = U256::from_be_slice(&log.data[0..32]);
            let amount = U256::from_be_slice(&log.data[32..64]);
            if amount == U256::ZERO {
                continue;
            }
            out.push(Movement {
                movement_id: hash::movement_id(&h, idx),
                from,
                to,
                asset: AssetId::Erc1155(log.address, token_id),
                amount,
                execution_index: idx,
                call_depth: 0,
                origin: MovementOrigin::Erc1155TransferLog,
            });
            idx += 1;
            continue;
        }
        if log.topics[0] != ERC20_TOPIC0 {
            continue;
        }
        let from = Address::from_slice(&log.topics[1][12..32]);
        let to = Address::from_slice(&log.topics[2][12..32]);
        if from.is_zero() && to.is_zero() {
            continue;
        }
        if log.topics.len() >= 4 {
            let token_id = U256::from_be_slice(&log.topics[3]);
            out.push(Movement {
                movement_id: hash::movement_id(&h, idx),
                from,
                to,
                asset: AssetId::Nft(log.address, token_id),
                amount: U256::from(1u8),
                execution_index: idx,
                call_depth: 0,
                origin: MovementOrigin::Erc721TransferLog,
            });
            idx += 1;
            continue;
        }
        let amount = if log.data.len() >= 32 {
            U256::from_be_slice(&log.data[0..32])
        } else {
            U256::ZERO
        };
        if amount == U256::ZERO {
            continue;
        }
        out.push(Movement {
            movement_id: hash::movement_id(&h, idx),
            from,
            to,
            asset: AssetId::Erc20(log.address),
            amount,
            execution_index: idx,
            call_depth: 0,
            origin: MovementOrigin::Erc20TransferLog,
        });
        idx += 1;
    }
    out
}

// Gas is never a movement in this engine; it is metadata only (see engine::gas_accounting).
