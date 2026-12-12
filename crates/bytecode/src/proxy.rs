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
    /// Reads an EIP-1967 slot and delegates. The implementation lives in
    /// storage, so finding it needs a state read at a given block.
    Eip1967 { slot: Eip1967Slot },
}

/// Which EIP-1967 slot the code reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Eip1967Slot {
    /// `keccak256("eip1967.proxy.implementation") - 1`
    Implementation,
    /// `keccak256("eip1967.proxy.beacon") - 1`
    Beacon,
}

impl Eip1967Slot {
    /// The storage slot this variant names.
    #[must_use]
    pub fn slot(self) -> B256 {
        match self {
            Eip1967Slot::Implementation => IMPLEMENTATION_SLOT,
            Eip1967Slot::Beacon => BEACON_SLOT,
        }
    }
}

/// `keccak256("eip1967.proxy.implementation") - 1`; checked by a test.
pub const IMPLEMENTATION_SLOT: B256 = B256::new([
    0x36, 0x08, 0x94, 0xa1, 0x3b, 0xa1, 0xa3, 0x21, 0x06, 0x67, 0xc8, 0x28, 0x49, 0x2d, 0xb9, 0x8d,
    0xca, 0x3e, 0x20, 0x76, 0xcc, 0x37, 0x35, 0xa9, 0x20, 0xa3, 0xca, 0x50, 0x5d, 0x38, 0x2b, 0xbc,
]);

/// `keccak256("eip1967.proxy.beacon") - 1`; checked by a test.
pub const BEACON_SLOT: B256 = B256::new([
    0xa3, 0xf0, 0xad, 0x74, 0xe5, 0x42, 0x3a, 0xeb, 0xfd, 0x80, 0xd3, 0xef, 0x43, 0x46, 0x57, 0x83,
    0x35, 0xa9, 0xa7, 0x2a, 0xea, 0xee, 0x59, 0xff, 0x6c, 0xb3, 0x58, 0x2b, 0x35, 0x13, 0x3d, 0x50,
]);

/// EIP-1167 runtime code before the 20-byte implementation address.
const EIP1167_PREFIX: [u8; 10] = [0x36, 0x3d, 0x3d, 0x37, 0x3d, 0x3d, 0x3d, 0x36, 0x3d, 0x73];
/// EIP-1167 runtime code after the implementation address.
const EIP1167_SUFFIX: [u8; 15] = [
    0x5a, 0xf4, 0x3d, 0x82, 0x80, 0x3e, 0x90, 0x3d, 0x91, 0x60, 0x2b, 0x57, 0xfd, 0x5b, 0xf3,
];

/// Detect a proxy pattern in runtime code.
///
/// EIP-1167 is an exact byte match. EIP-1967 needs the code to push one of the
/// standard slots, `SLOAD`, and `DELEGATECALL` somewhere; a contract that only
/// manages the slot for another proxy (an admin helper) would also match, so
/// callers report it as what the code does, not as proof of upgradeability.
#[must_use]
pub fn detect(code: &[u8]) -> Option<Proxy> {
    if let Some(implementation) = eip1167_implementation(code) {
        return Some(Proxy::Eip1167 { implementation });
    }
    let mut slot = None;
    let mut sloads = false;
    let mut delegates = false;
    for ins in instructions(code) {
        match ins.opcode {
            op::PUSH32 if ins.data == IMPLEMENTATION_SLOT.as_slice() => {
                slot = Some(Eip1967Slot::Implementation);
            }
            op::PUSH32 if ins.data == BEACON_SLOT.as_slice() && slot.is_none() => {
                slot = Some(Eip1967Slot::Beacon);
            }
            op::SLOAD => sloads = true,
            op::DELEGATECALL => delegates = true,
            _ => {}
        }
    }
    match slot {
        Some(slot) if sloads && delegates => Some(Proxy::Eip1967 { slot }),
        _ => None,
    }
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
    use super::*;
    use alloy_primitives::{address, keccak256, U256};

    fn eip1967_slot(label: &str) -> B256 {
        B256::from(U256::from_be_bytes(keccak256(label.as_bytes()).0) - U256::from(1))
    }

    #[test]
    fn slot_constants_match_the_eip() {
        assert_eq!(
            IMPLEMENTATION_SLOT,
            eip1967_slot("eip1967.proxy.implementation")
        );
        assert_eq!(BEACON_SLOT, eip1967_slot("eip1967.proxy.beacon"));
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
        // One extra byte and it is no longer the template.
        code.push(0x00);
        assert_eq!(detect(&code), None);
    }

    #[test]
    fn detects_an_eip1967_proxy() {
        let mut code = vec![op::PUSH32];
        code.extend(IMPLEMENTATION_SLOT.as_slice());
        code.extend([op::SLOAD, op::DELEGATECALL]);
        assert_eq!(
            detect(&code),
            Some(Proxy::Eip1967 {
                slot: Eip1967Slot::Implementation
            })
        );
    }

    #[test]
    fn the_slot_alone_is_not_a_proxy() {
        let mut code = vec![op::PUSH32];
        code.extend(IMPLEMENTATION_SLOT.as_slice());
        code.push(op::SLOAD);
        assert_eq!(detect(&code), None);
    }
}
