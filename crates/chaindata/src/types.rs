//! The few shared types the data layer needs, carried over from the archived
//! transaction engine (`archive/paralens-txn-engine`, crates/core) so this crate
//! stands alone.

use std::collections::BTreeMap;

use alloy_primitives::{Address, I256, U256};

/// The kind of EVM call that opened a trace frame.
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

/// One frame of a transaction's call tree, in depth-first order.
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

/// A single account's native balance delta from `prestateTracer` with `diffMode: true`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeBalanceDelta {
    pub address: Address,
    pub pre: U256,
    pub post: U256,
    pub signed_delta: I256,
}

/// Ground-truth balance diffs from `prestateTracer` with `diffMode: true`,
/// keyed by address. ERC-20 diffs need storage-slot interpretation and are not
/// derived here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BalanceDiff {
    pub native: BTreeMap<Address, NativeBalanceDelta>,
}

/// Ethereum mainnet Uniswap V4 PoolManager. Trace normalization needs it:
/// V4 swap legs settle internally and are recovered from its frames.
pub const V4_POOL_MANAGER: Address = Address::new([
    0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x44, 0x4c, 0x5d, 0xc7, 0x5c, 0xB3, 0x58, 0x38, 0x0D, 0x2e,
    0x3d, 0xE0, 0x8a, 0x90,
]);

/// Morpho Blue singleton (same address on every chain it is deployed to).
pub const MORPHO_BLUE_ADDRESS: &str = "0xbbbbbbbbbb9cc5e90e3b3af64bdaf62c37eeffcb";
