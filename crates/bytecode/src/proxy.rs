//! Proxy patterns recognisable from runtime code alone.

use alloy_primitives::{Address, B256};
use serde::{Deserialize, Serialize};

use crate::disasm::{instructions, op};

/// A recognised proxy pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Proxy {
    /// EIP-1167 minimal proxy. The implementation is fixed in the code.
    Eip1167 { implementation: Address },
    /// A 44-byte forwarding proxy, shorter than EIP-1167 and common on Base:
    /// copies the calldata, `DELEGATECALL`s a fixed implementation with all
    /// gas, and returns or reverts with its data. Found by running ParaLens
    /// over a live hour of Base deployments (389 of them).
    CompactClone { implementation: Address },
    /// Reads the implementation from a well-known storage slot and delegates.
    /// Finding the implementation needs a state read at a given block.
    StorageSlot { slot: ProxySlot },
    /// Safe (Gnosis Safe) proxy: implementation in storage slot 0, answers
    /// `masterCopy()` itself and delegates everything else.
    Safe,
    /// EIP-7702 delegation designator: the code is exactly `0xef0100` and the
    /// address whose code the account runs. The account is usually an
    /// externally owned account that signed the delegation; its key can still
    /// sign transactions, so it is not followed like a clone.
    Eip7702Delegation { delegate: Address },
}

/// Which well-known slot a storage-slot proxy reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxySlot {
    /// `keccak256("eip1967.proxy.implementation") - 1`
    Eip1967Implementation,
    /// `keccak256("eip1967.proxy.beacon") - 1`
    Eip1967Beacon,
    /// `keccak256("org.zeppelinos.proxy.implementation")`, used by pre-EIP-1967
    /// OpenZeppelin proxies (for example mainnet USDC).
    ZeppelinOs,
}

impl ProxySlot {
    pub const ALL: [ProxySlot; 3] = [
        ProxySlot::Eip1967Implementation,
        ProxySlot::Eip1967Beacon,
        ProxySlot::ZeppelinOs,
    ];

    /// The storage slot this variant names.
    #[must_use]
    pub fn slot(self) -> B256 {
        match self {
            ProxySlot::Eip1967Implementation => EIP1967_IMPLEMENTATION_SLOT,
            ProxySlot::Eip1967Beacon => EIP1967_BEACON_SLOT,
            ProxySlot::ZeppelinOs => ZEPPELINOS_IMPLEMENTATION_SLOT,
        }
    }

    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            ProxySlot::Eip1967Implementation => "EIP-1967 implementation slot",
            ProxySlot::Eip1967Beacon => "EIP-1967 beacon slot",
            ProxySlot::ZeppelinOs => "ZeppelinOS implementation slot",
        }
    }
}

/// `keccak256("eip1967.proxy.implementation") - 1`; checked by a test.
pub const EIP1967_IMPLEMENTATION_SLOT: B256 = B256::new([
    0x36, 0x08, 0x94, 0xa1, 0x3b, 0xa1, 0xa3, 0x21, 0x06, 0x67, 0xc8, 0x28, 0x49, 0x2d, 0xb9, 0x8d,
    0xca, 0x3e, 0x20, 0x76, 0xcc, 0x37, 0x35, 0xa9, 0x20, 0xa3, 0xca, 0x50, 0x5d, 0x38, 0x2b, 0xbc,
]);

/// `keccak256("eip1967.proxy.beacon") - 1`; checked by a test.
pub const EIP1967_BEACON_SLOT: B256 = B256::new([
    0xa3, 0xf0, 0xad, 0x74, 0xe5, 0x42, 0x3a, 0xeb, 0xfd, 0x80, 0xd3, 0xef, 0x43, 0x46, 0x57, 0x83,
    0x35, 0xa9, 0xa7, 0x2a, 0xea, 0xee, 0x59, 0xff, 0x6c, 0xb3, 0x58, 0x2b, 0x35, 0x13, 0x3d, 0x50,
]);

/// `keccak256("org.zeppelinos.proxy.implementation")`; checked by a test.
pub const ZEPPELINOS_IMPLEMENTATION_SLOT: B256 = B256::new([
    0x70, 0x50, 0xc9, 0xe0, 0xf4, 0xca, 0x76, 0x9c, 0x69, 0xbd, 0x3a, 0x8e, 0xf7, 0x40, 0xbc, 0x37,
    0x93, 0x4f, 0x8e, 0x2c, 0x03, 0x6e, 0x5a, 0x72, 0x3f, 0xd8, 0xee, 0x04, 0x8e, 0xd3, 0xf8, 0xc3,
]);

/// The `masterCopy()` selector the Safe proxy answers itself; checked by a
/// test. Safe proxies built by older compilers push it left-aligned in a
/// 32-byte word (`PUSH32 a619486e00…`); the 1.3.0 proxy (solc 0.7.6) pushes it
/// as a plain `PUSH4` and compares it with the shifted call data.
const SAFE_MASTER_COPY_SELECTOR: [u8; 4] = [0xa6, 0x19, 0x48, 0x6e];

/// EIP-1167 runtime code before the 20-byte implementation address.
const EIP1167_PREFIX: [u8; 10] = [0x36, 0x3d, 0x3d, 0x37, 0x3d, 0x3d, 0x3d, 0x36, 0x3d, 0x73];
/// EIP-1167 runtime code after the implementation address.
const EIP1167_SUFFIX: [u8; 15] = [
    0x5a, 0xf4, 0x3d, 0x82, 0x80, 0x3e, 0x90, 0x3d, 0x91, 0x60, 0x2b, 0x57, 0xfd, 0x5b, 0xf3,
];

impl Proxy {
    /// The implementation a clone delegates to, when the code fixes it.
    /// `None` for proxies that read it from storage, where it can change.
    #[must_use]
    pub fn fixed_implementation(&self) -> Option<Address> {
        match self {
            Proxy::Eip1167 { implementation } | Proxy::CompactClone { implementation } => {
                Some(*implementation)
            }
            Proxy::StorageSlot { .. } | Proxy::Safe | Proxy::Eip7702Delegation { .. } => None,
        }
    }
}

/// The EIP-7702 delegation designator prefix.
pub const EIP7702_PREFIX: [u8; 3] = [0xef, 0x01, 0x00];

/// The delegate of an EIP-7702 delegated account, when `code` is exactly the
/// 23-byte designator.
#[must_use]
pub fn eip7702_delegate(code: &[u8]) -> Option<Address> {
    (code.len() == 23 && code[..3] == EIP7702_PREFIX).then(|| Address::from_slice(&code[3..]))
}

/// The 44-byte compact clone before the implementation address.
const COMPACT_PREFIX: [u8; 11] = [
    0x3d, 0x3d, 0x3d, 0x3d, 0x36, 0x3d, 0x3d, 0x37, 0x36, 0x3d, 0x73,
];
/// The 44-byte compact clone after the implementation address.
const COMPACT_SUFFIX: [u8; 13] = [
    0x5a, 0xf4, 0x3d, 0x3d, 0x93, 0x80, 0x3e, 0x60, 0x2a, 0x57, 0xfd, 0x5b, 0xf3,
];

fn compact_clone_implementation(code: &[u8]) -> Option<Address> {
    let len = COMPACT_PREFIX.len() + 20 + COMPACT_SUFFIX.len();
    if code.len() != len || !code.starts_with(&COMPACT_PREFIX) || !code.ends_with(&COMPACT_SUFFIX) {
        return None;
    }
    Some(Address::from_slice(
        &code[COMPACT_PREFIX.len()..COMPACT_PREFIX.len() + 20],
    ))
}

/// Detect a proxy pattern in runtime code.
///
/// EIP-1167 is an exact byte match. The others need the code to push the
/// pattern's constant, `SLOAD`, and `DELEGATECALL`. A contract that only
/// manages the slot for another proxy would also match, so callers describe
/// this as what the code does, not as proof of upgradeability.
#[must_use]
pub fn detect(code: &[u8]) -> Option<Proxy> {
    if let Some(delegate) = eip7702_delegate(code) {
        return Some(Proxy::Eip7702Delegation { delegate });
    }
    if let Some(implementation) = eip1167_implementation(code) {
        return Some(Proxy::Eip1167 { implementation });
    }
    if let Some(implementation) = compact_clone_implementation(code) {
        return Some(Proxy::CompactClone { implementation });
    }
    let mut slot = None;
    let mut safe_word = false;
    let mut sloads = false;
    let mut delegates = false;
    for ins in instructions(code) {
        match ins.opcode {
            op::PUSH32 => {
                if let Some(found) = ProxySlot::ALL
                    .into_iter()
                    .find(|s| ins.data == s.slot().as_slice())
                {
                    // Prefer the implementation slot if several appear.
                    if slot.is_none() || found == ProxySlot::Eip1967Implementation {
                        slot = Some(found);
                    }
                }
                // Push data is shorter than 32 bytes when the code ends mid-push.
                if ins.data.len() == 32
                    && ins.data[..4] == SAFE_MASTER_COPY_SELECTOR
                    && ins.data[4..].iter().all(|b| *b == 0)
                {
                    safe_word = true;
                }
            }
            op::PUSH4 if ins.data == SAFE_MASTER_COPY_SELECTOR => safe_word = true,
            op::SLOAD => sloads = true,
            op::DELEGATECALL => delegates = true,
            _ => {}
        }
    }
    if !(sloads && delegates) {
        return None;
    }
    if safe_word {
        return Some(Proxy::Safe);
    }
    slot.map(|slot| Proxy::StorageSlot { slot })
}

fn eip1167_implementation(code: &[u8]) -> Option<Address> {
    let expected_len = EIP1167_PREFIX.len() + 20 + EIP1167_SUFFIX.len();
    if code.len() != expected_len
        || !code.starts_with(&EIP1167_PREFIX)
        || !code.ends_with(&EIP1167_SUFFIX)
    {
        return None;
    }
    Some(Address::from_slice(
        &code[EIP1167_PREFIX.len()..EIP1167_PREFIX.len() + 20],
    ))
}

#[cfg(test)]
mod tests {

    #[test]
    fn compact_clone_is_recognised() {
        // A live Base deployment (one of 389 in the hour of 2026-12-12).
        let code = crate::parse_hex(
            "3d3d3d3d363d3d37363d73db7b520bb5c3a2c5d4871198081911359f93be875af43d3d93803e602a57fd5bf3",
        )
        .unwrap();
        assert_eq!(
            detect(&code),
            Some(Proxy::CompactClone {
                implementation: address!("db7b520bb5c3a2c5d4871198081911359f93be87")
            })
        );
        // One byte off is not a match.
        let mut bad = code.clone();
        bad[43] = 0x00;
        assert_eq!(detect(&bad), None);
    }

    #[test]
    fn truncated_push_data_at_the_end_never_panics() {
        // Found on Base: code ending in a bare PUSH32 (and partial pushes).
        for tail in [
            vec![op::PUSH32],
            vec![op::PUSH32, 0xa6, 0x19],
            vec![op::PUSH4, 0xa6],
        ] {
            let mut code = vec![op::SLOAD, op::DELEGATECALL];
            code.extend(tail);
            assert_eq!(detect(&code), None);
        }
    }
    use super::*;
    use crate::selectors::Selector;
    use alloy_primitives::{address, keccak256, U256};

    fn eip1967_slot(label: &str) -> B256 {
        B256::from(U256::from_be_bytes(keccak256(label.as_bytes()).0) - U256::from(1))
    }

    #[test]
    fn slot_constants_match_their_definitions() {
        assert_eq!(
            EIP1967_IMPLEMENTATION_SLOT,
            eip1967_slot("eip1967.proxy.implementation")
        );
        assert_eq!(EIP1967_BEACON_SLOT, eip1967_slot("eip1967.proxy.beacon"));
        assert_eq!(
            ZEPPELINOS_IMPLEMENTATION_SLOT,
            keccak256("org.zeppelinos.proxy.implementation")
        );
        assert_eq!(
            Selector::of("masterCopy()").0,
            SAFE_MASTER_COPY_SELECTOR,
            "Safe proxy constant is the masterCopy() selector"
        );
    }

    #[test]
    fn detects_a_minimal_proxy() {
        let target = address!("bebebebebebebebebebebebebebebebebebebebe");
        let mut code = EIP1167_PREFIX.to_vec();
        code.extend(target.as_slice());
        code.extend(EIP1167_SUFFIX);
        assert_eq!(
            detect(&code),
            Some(Proxy::Eip1167 {
                implementation: target
            })
        );
        code.push(0x00);
        assert_eq!(detect(&code), None);
    }

    fn slot_proxy(word: &[u8]) -> Vec<u8> {
        let mut code = vec![op::PUSH32];
        code.extend(word);
        code.extend([op::SLOAD, op::DELEGATECALL]);
        code
    }

    #[test]
    fn detects_storage_slot_proxies() {
        for slot in ProxySlot::ALL {
            assert_eq!(
                detect(&slot_proxy(slot.slot().as_slice())),
                Some(Proxy::StorageSlot { slot })
            );
        }
    }

    #[test]
    fn detects_a_safe_proxy() {
        let mut word = [0u8; 32];
        word[..4].copy_from_slice(&SAFE_MASTER_COPY_SELECTOR);
        assert_eq!(detect(&slot_proxy(&word)), Some(Proxy::Safe));
    }

    /// Runtime code of a Safe 1.3.0 proxy on Ethereum mainnet
    /// (`0x88b3059db1c297f7ac7156fb2ddb9c1571ddc61f`), which pushes the
    /// selector with `PUSH4` rather than as a left-aligned word.
    const SAFE_130_PROXY: &str = "608060405260005463a619486e60003560e01c14156024578060601b606c5260206060f35b3660008037600080366000845af43d6000803e806040573d6000fd5b3d6000f3fea2646970667358221220e61834ebd2d8cd909d362bf67c47ef58fd665df38e6dd036ce65611101d072e964736f6c63430007060033";

    #[test]
    fn detects_the_deployed_safe_130_proxy() {
        let code = crate::parse_hex(SAFE_130_PROXY).unwrap();
        assert_eq!(detect(&code), Some(Proxy::Safe));
    }

    #[test]
    fn the_slot_alone_is_not_a_proxy() {
        let mut code = vec![op::PUSH32];
        code.extend(EIP1967_IMPLEMENTATION_SLOT.as_slice());
        code.push(op::SLOAD);
        assert_eq!(detect(&code), None);
    }

    #[test]
    fn eip7702_designator_is_a_delegation() {
        let mut code = EIP7702_PREFIX.to_vec();
        code.extend([0x63; 20]);
        assert_eq!(
            detect(&code),
            Some(Proxy::Eip7702Delegation {
                delegate: Address::repeat_byte(0x63)
            })
        );
        assert_eq!(detect(&code).unwrap().fixed_implementation(), None);
        code.push(0);
        assert_eq!(eip7702_delegate(&code), None, "exactly 23 bytes");
    }
}
