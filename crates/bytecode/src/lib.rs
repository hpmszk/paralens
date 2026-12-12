//! EVM bytecode analysis: the deterministic base of the contract explainer.
//!
//! Everything here works on deployed (runtime) bytecode alone, with no network
//! and no source code, because more than 99% of Ethereum contracts are not
//! verified. Each result is something a reader can check against the bytes:
//!
//! * [`disasm`] — walk the instructions, keeping push data and offsets.
//! * [`metadata`] — split off the Solidity/Vyper CBOR metadata tail.
//! * [`selectors`] — function selectors the dispatcher compares against.
//! * [`interfaces`] — standard interfaces (ERC-20, ERC-721) whose every
//!   selector appears in the dispatcher.
//! * [`proxy`] — EIP-1167 minimal proxies and EIP-1967 upgradeable proxies.
//! * [`fingerprint`] — exact and skeleton hashes that group copies of the same
//!   contract across deployments.
//!
//! [`analyze`] runs all of them.

pub mod disasm;
pub mod fingerprint;
pub mod interfaces;
pub mod metadata;
pub mod proxy;
pub mod selectors;

use alloy_primitives::{keccak256, B256};
use serde::{Deserialize, Serialize};

pub use fingerprint::Fingerprint;
pub use interfaces::Interface;
pub use proxy::Proxy;
pub use selectors::Selector;

/// Everything [`analyze`] can say about a piece of runtime bytecode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analysis {
    /// keccak-256 of the full runtime code: what `EXTCODEHASH` returns.
    pub code_hash: B256,
    /// Runtime code size in bytes.
    pub size: usize,
    /// Length of the CBOR metadata tail, when one was found.
    pub metadata_len: Option<usize>,
    /// Selectors the dispatcher compares the call data against, sorted.
    pub selectors: Vec<Selector>,
    /// Standard interfaces whose every selector appears in the dispatcher.
    pub interfaces: Vec<Interface>,
    /// The proxy pattern, if the code is a recognised proxy.
    pub proxy: Option<Proxy>,
    pub fingerprint: Fingerprint,
}

/// Analyze runtime bytecode.
#[must_use]
pub fn analyze(code: &[u8]) -> Analysis {
    let split = metadata::split(code);
    let selectors = selectors::dispatcher_selectors(split.code);
    Analysis {
        code_hash: keccak256(code),
        size: code.len(),
        metadata_len: split.metadata.map(<[u8]>::len),
        interfaces: interfaces::implemented(&selectors),
        proxy: proxy::detect(code),
        fingerprint: Fingerprint::of(code),
        selectors,
    }
}

/// Parse `0x`-prefixed or bare hex into bytes. Whitespace is ignored, so a
/// file of hex with a trailing newline parses.
///
/// # Errors
/// Returns the hex decoder's error for odd-length or non-hex input.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, hex::FromHexError> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    hex::decode(compact.strip_prefix("0x").unwrap_or(&compact))
}

#[cfg(test)]
pub(crate) mod asm {
    //! A tiny assembler for building test bytecode by opcode name.
    use crate::disasm::op;

    pub fn push4(selector: [u8; 4]) -> Vec<u8> {
        let mut out = vec![op::PUSH1 + 3];
        out.extend(selector);
        out
    }

    /// A solc-style dispatcher: one `DUP1 PUSH4 sel EQ PUSH2 dest JUMPI` per
    /// selector, the shape the legacy code generator emits.
    pub fn dispatcher(selectors: &[[u8; 4]]) -> Vec<u8> {
        // PUSH1 0xe0 CALLDATALOAD ... SHR: load the selector.
        let mut code = vec![op::PUSH1, 0x00, 0x35, op::PUSH1, 0xe0, 0x1c];
        for (i, sel) in selectors.iter().enumerate() {
            code.push(op::DUP1);
            code.extend(push4(*sel));
            code.push(op::EQ);
            code.extend([op::PUSH1 + 1, 0x01, i as u8]);
            code.push(op::JUMPI);
        }
        code.push(0x00); // STOP
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_reports_a_dispatcher_and_an_interface() {
        let selectors: Vec<[u8; 4]> = Interface::Erc20.selectors().iter().map(|s| s.0).collect();
        let code = asm::dispatcher(&selectors);
        let analysis = analyze(&code);
        assert_eq!(analysis.selectors.len(), 6);
        assert_eq!(analysis.interfaces, vec![Interface::Erc20]);
        assert_eq!(analysis.proxy, None);
        assert_eq!(analysis.size, code.len());
        assert_eq!(analysis.code_hash, keccak256(&code));
    }

    #[test]
    fn parse_hex_accepts_prefix_and_whitespace() {
        assert_eq!(parse_hex("0x60 00\n").unwrap(), vec![0x60, 0x00]);
        assert_eq!(parse_hex("6000").unwrap(), vec![0x60, 0x00]);
        assert!(parse_hex("0x600").is_err());
    }
}
