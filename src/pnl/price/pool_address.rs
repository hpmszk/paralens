//! Deterministic CREATE2 pool address computation for Uniswap V2 and V3.

use super::constants;
use crate::engine::keccak256;
use alloy_primitives::Address;

/// Compute Uniswap V2 pair address via CREATE2.
///
/// `pair = keccak256(0xff ++ factory ++ keccak256(sort(token_a, token_b)) ++ init_code_hash)[12..]`
pub fn v2_pair_address(token_a: Address, token_b: Address) -> Address {
    let (token0, token1) = if token_a < token_b {
        (token_a, token_b)
    } else {
        (token_b, token_a)
    };

    let mut inner = Vec::with_capacity(40);
    inner.extend_from_slice(token0.as_slice());
    inner.extend_from_slice(token1.as_slice());
    let salt = keccak256(&inner);

    create2(
        constants::UNISWAP_V2_FACTORY,
        &salt,
        &constants::UNISWAP_V2_INIT_CODE_HASH,
    )
}

/// Compute Uniswap V3 pool address via CREATE2.
///
/// Salt = `keccak256(abi.encode(token0, token1, fee))`.
pub fn v3_pool_address(token_a: Address, token_b: Address, fee: u32) -> Address {
    let (token0, token1) = if token_a < token_b {
        (token_a, token_b)
    } else {
        (token_b, token_a)
    };

    // abi.encode(address, address, uint24) — each slot is 32 bytes, fee is right-padded
    let mut inner = [0u8; 96];
    inner[12..32].copy_from_slice(token0.as_slice());
    inner[44..64].copy_from_slice(token1.as_slice());
    inner[93] = (fee & 0xFF) as u8;
    inner[92] = ((fee >> 8) & 0xFF) as u8;
    inner[91] = ((fee >> 16) & 0xFF) as u8;
    let salt = keccak256(&inner);

    create2(
        constants::UNISWAP_V3_FACTORY,
        &salt,
        &constants::UNISWAP_V3_INIT_CODE_HASH,
    )
}

/// Generic CREATE2 address: `keccak256(0xff ++ deployer ++ salt ++ init_code_hash)[12..]`.
fn create2(deployer: Address, salt: &[u8; 32], init_code_hash: &[u8; 32]) -> Address {
    let mut buf = Vec::with_capacity(1 + 20 + 32 + 32);
    buf.push(0xff);
    buf.extend_from_slice(deployer.as_slice());
    buf.extend_from_slice(salt);
    buf.extend_from_slice(init_code_hash);
    let hash = keccak256(&buf);
    Address::from_slice(&hash[12..32])
}
