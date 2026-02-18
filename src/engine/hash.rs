//! Deterministic hashing: movement_id / transfer_id and flow_hash.
//! Rule: keccak256(tx_hash || execution_index_be_u32), first 8 bytes big-endian = u64.

use tiny_keccak::{Hasher, Keccak};

/// movement_id / transfer_id from tx hash and execution index.
pub fn movement_id(tx_hash: &[u8; 32], execution_index: u32) -> u64 {
    let mut hasher = Keccak::v256();
    hasher.update(tx_hash);
    hasher.update(&execution_index.to_be_bytes());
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
