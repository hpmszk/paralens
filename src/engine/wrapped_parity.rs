//! Tokens treated as economically equivalent to native ETH for flow normalization (mainnet).
//!
//! Lives in the engine layer so semantic/L6 does not depend on L7 pricing modules.

use alloy_primitives::Address;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Ethereum mainnet WETH — also used as an infrastructure “sink” in user-boundary heuristics.
pub const MAINNET_WETH: Address = Address::new([
    0xc0, 0x2a, 0xaa, 0x39, 0xb2, 0x23, 0xfe, 0x8d, 0x0a, 0x0e, 0x5c, 0x4f, 0x27, 0xea, 0xd9, 0x08, 0x3c, 0x75,
    0x6c, 0xc2,
]);

/// Ethereum mainnet USDC (tests / evidence helpers).
pub const MAINNET_USDC: Address = Address::new([
    0xa0, 0xb8, 0x69, 0x91, 0xc6, 0x21, 0x8b, 0x36, 0xc1, 0xd1, 0x9d, 0x4a, 0x2e, 0x9e, 0xb0, 0xce, 0x36, 0x06,
    0xeb, 0x48,
]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrappedMapping {
    NativeEth,
}

/// Wrapped assets priced like native ETH (WETH, stETH-like).
pub static WRAPPED_PARITY: LazyLock<HashMap<Address, WrappedMapping>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    m.insert(MAINNET_WETH, WrappedMapping::NativeEth);
    m.insert(
        Address::new([
            0xae, 0x7a, 0xb9, 0x65, 0x20, 0xde, 0x3a, 0x18, 0xe5, 0xe1, 0x11, 0xb5, 0xea, 0xab, 0x09, 0x53, 0x12,
            0xd7, 0xfe, 0x84,
        ]),
        WrappedMapping::NativeEth,
    ); // stETH
    m.insert(
        Address::new([
            0x7f, 0x39, 0xc5, 0x81, 0xf5, 0x95, 0xb5, 0x3c, 0x5c, 0xb1, 0x9b, 0xd0, 0xb3, 0xf8, 0xda, 0x6c, 0x93,
            0x5e, 0x2c, 0xa0,
        ]),
        WrappedMapping::NativeEth,
    ); // wstETH
    m
});
