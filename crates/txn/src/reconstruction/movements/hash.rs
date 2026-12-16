//! Deterministic hashing: movement_id / transfer_id and flow_hash.
//!
//! `movement_id` is derived from **transfer content and provenance**, not from causal
//! `execution_index`, so reordering movements for unified execution timeline does not
//! change stable transfer identity. Trace rows are keyed by `trace_address` path bytes,
//! not their index in the provider trace array (ordering-independent under permutation tests).

use alloy_primitives::{Address, U256};
use tiny_keccak::{Hasher, Keccak};

/// Sentinel for "no log index" in movement id payload.
pub const MOVEMENT_ID_ABSENT: u32 = u32::MAX;

/// Stable movement / transfer id.
pub fn movement_id(
    tx_hash: &[u8; 32],
    origin_byte: u8,
    log_index: u32,
    trace_path_wire: &[u8],
    from: Address,
    to: Address,
    asset_wire: &[u8],
    amount: U256,
) -> u64 {
    let mut hasher = Keccak::v256();
    hasher.update(tx_hash);
    hasher.update(&[origin_byte]);
    hasher.update(&log_index.to_be_bytes());
    hasher.update(&(trace_path_wire.len() as u32).to_be_bytes());
    hasher.update(trace_path_wire);
    hasher.update(from.as_slice());
    hasher.update(to.as_slice());
    hasher.update(asset_wire);
    hasher.update(&amount.to_be_bytes::<32>());
    let mut out = [0u8; 32];
    hasher.finalize(&mut out);
    u64::from_be_bytes(out[0..8].try_into().unwrap())
}

/// Test / synthetic transfers: unique id from tx hash + monotonic index only (not for production paths).
pub fn movement_id_synthetic(tx_hash: &[u8; 32], synthetic_key: u32) -> u64 {
    let mut hasher = Keccak::v256();
    hasher.update(tx_hash);
    hasher.update(b"synthetic_v1");
    hasher.update(&synthetic_key.to_be_bytes());
    let mut out = [0u8; 32];
    hasher.finalize(&mut out);
    u64::from_be_bytes(out[0..8].try_into().unwrap())
}

/// keccak256 of bytes (for flow_hash).
pub fn keccak256(input: &[u8]) -> [u8; 32] {
    let mut hasher = Keccak::v256();
    hasher.update(input);
    let mut out = [0u8; 32];
    hasher.finalize(&mut out);
    out
}
