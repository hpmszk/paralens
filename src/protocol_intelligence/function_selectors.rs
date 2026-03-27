//! Function selector / event topic detection for protocol actions.
//!
//! Detects high-confidence protocol actions from tx input data and log topics.
//! Only covers actions where structural inference is known to fail.

use crate::engine::{RawLog, RawTransaction};

/// Protocol-level action detected from ABI selectors or event topics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProtocolAction {
    Liquidation,
    Borrow,
    Repay,
    Deposit,
    Withdraw,
    Swap,
    FlashLoan,
    Unknown,
}

// 4-byte function selectors (keccak256 prefix)
mod selectors {
    // Aave V2/V3: liquidationCall(address,address,address,uint256,bool)
    pub const AAVE_LIQUIDATION_CALL: [u8; 4] = [0x00, 0xa7, 0x18, 0xa9];
    // Compound V3: absorb(address,address[])
    pub const COMPOUND_V3_ABSORB: [u8; 4] = [0x4a, 0x62, 0x57, 0x97];
    // Compound V2: liquidateBorrow(address,uint256,address)
    pub const COMPOUND_V2_LIQUIDATE: [u8; 4] = [0xf5, 0xe3, 0xc4, 0x62];
    // Aave V2/V3: borrow(address,uint256,uint256,uint16,address) — same selector both versions
    pub const AAVE_BORROW: [u8; 4] = [0xa4, 0x15, 0xbc, 0xad];
    // Aave V2/V3: repay(address,uint256,uint256,address)
    pub const AAVE_REPAY: [u8; 4] = [0x57, 0x3e, 0xba, 0x17];
    // Aave V2: deposit(address,uint256,address,uint16)
    pub const AAVE_V2_DEPOSIT: [u8; 4] = [0xe8, 0xed, 0xa9, 0xdf];
    // Aave V3: supply(address,uint256,address,uint16)
    pub const AAVE_V3_SUPPLY: [u8; 4] = [0x61, 0x7b, 0xa0, 0x37];
    // Aave V2/V3: withdraw(address,uint256,address)
    pub const AAVE_WITHDRAW: [u8; 4] = [0x69, 0x32, 0x8d, 0xec];
    // Aave V2/V3: flashLoan(...)
    pub const AAVE_FLASHLOAN: [u8; 4] = [0xab, 0x9c, 0x4b, 0x5d];
    // Morpho Blue: liquidate(...)
    pub const MORPHO_LIQUIDATE: [u8; 4] = [0x05, 0xb2, 0x23, 0xee];
}

// Event topic0 hashes for log-based detection
mod topics {
    // Aave V2/V3: LiquidationCall(address,address,address,uint256,uint256,address,bool)
    pub const AAVE_LIQUIDATION_CALL_EVENT: [u8; 32] = [
        0xe4, 0x13, 0xa3, 0x21, 0xe8, 0x68, 0x1d, 0x83,
        0x1f, 0x4b, 0x00, 0x79, 0xc1, 0x98, 0x98, 0x2d,
        0x15, 0x77, 0xce, 0xcd, 0x62, 0xfc, 0x7a, 0xf8,
        0xa4, 0x2b, 0x4b, 0x26, 0xb7, 0x37, 0x5f, 0xc4,
    ];
    // Compound V3: AbsorbCollateral(address,address,address,uint256,uint256)
    pub const COMPOUND_V3_ABSORB_COLLATERAL: [u8; 32] = [
        0x1f, 0x69, 0xc8, 0x90, 0x55, 0x96, 0x95, 0x04,
        0x8e, 0xc3, 0xb9, 0x93, 0x18, 0x0d, 0x88, 0x47,
        0x3f, 0x70, 0x54, 0xed, 0x75, 0xbd, 0x97, 0x08,
        0x7f, 0xd5, 0x7e, 0xf3, 0x42, 0xc6, 0x80, 0x22,
    ];
}

/// Detect protocol action from the transaction's input data (calldata).
pub fn detect_protocol_action(tx: &RawTransaction) -> Option<ProtocolAction> {
    // Need traces to inspect the top-level call's input.
    // Use the first trace which is typically the top-level call.
    // However, we also need to scan deeper traces for protocol interactions.
    detect_from_traces(tx)
}

/// Detect protocol action from transaction logs (events).
pub fn detect_protocol_action_from_logs(logs: &[RawLog]) -> Option<ProtocolAction> {
    for log in logs {
        if log.topics.is_empty() {
            continue;
        }
        let topic0 = log.topics[0];
        if topic0 == topics::AAVE_LIQUIDATION_CALL_EVENT {
            return Some(ProtocolAction::Liquidation);
        }
        if topic0 == topics::COMPOUND_V3_ABSORB_COLLATERAL {
            return Some(ProtocolAction::Liquidation);
        }
    }
    None
}

fn detect_from_traces(tx: &RawTransaction) -> Option<ProtocolAction> {
    for trace in &tx.traces {
        if let Some(to) = trace.to {
            // Check if the trace target is a known lending pool
            let role = super::classify_address(&to);
            let is_lending = matches!(role, super::AddressRole::LendingPool);

            if let Some(ref call_type) = trace.call_type {
                if call_type == "call" || call_type == "delegatecall" {
                    // Extract 4-byte selector from trace input if available.
                    // Traces don't carry input data directly in our model,
                    // so we rely on log-based detection below.
                    let _ = is_lending;
                }
            }
        }
    }

    // Primary detection: scan logs for high-confidence events
    detect_protocol_action_from_logs(&tx.logs)
}

/// Detect protocol action purely from a 4-byte function selector.
/// Useful when calldata is available (e.g., from trace input or tx.input).
pub fn detect_from_selector(selector: &[u8; 4]) -> Option<ProtocolAction> {
    match *selector {
        selectors::AAVE_LIQUIDATION_CALL => Some(ProtocolAction::Liquidation),
        selectors::COMPOUND_V3_ABSORB => Some(ProtocolAction::Liquidation),
        selectors::COMPOUND_V2_LIQUIDATE => Some(ProtocolAction::Liquidation),
        selectors::MORPHO_LIQUIDATE => Some(ProtocolAction::Liquidation),
        selectors::AAVE_BORROW => Some(ProtocolAction::Borrow),
        selectors::AAVE_REPAY => Some(ProtocolAction::Repay),
        selectors::AAVE_V2_DEPOSIT | selectors::AAVE_V3_SUPPLY => Some(ProtocolAction::Deposit),
        selectors::AAVE_WITHDRAW => Some(ProtocolAction::Withdraw),
        selectors::AAVE_FLASHLOAN => Some(ProtocolAction::FlashLoan),
        _ => None,
    }
}

/// Check if any address in the transaction is a known lending pool.
pub fn has_lending_pool_interaction(tx: &RawTransaction) -> bool {
    if let Some(to) = tx.to {
        if matches!(super::classify_address(&to), super::AddressRole::LendingPool) {
            return true;
        }
    }
    for trace in &tx.traces {
        if let Some(to) = trace.to {
            if matches!(super::classify_address(&to), super::AddressRole::LendingPool) {
                return true;
            }
        }
    }
    false
}
