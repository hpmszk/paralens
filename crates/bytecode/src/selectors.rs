//! Function selectors recovered from the dispatcher.

use std::collections::BTreeSet;

use alloy_primitives::keccak256;
use serde::{Deserialize, Serialize};

use crate::disasm::{instructions, op, Instruction};

/// A 4-byte function selector, serialized as `0x`-prefixed hex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Selector(pub [u8; 4]);

impl Selector {
    /// The selector of a canonical signature such as `transfer(address,uint256)`.
    #[must_use]
    pub fn of(signature: &str) -> Self {
        let hash = keccak256(signature.as_bytes());
        Self([hash[0], hash[1], hash[2], hash[3]])
    }
}

impl std::fmt::Display for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "0x{}", hex::encode(self.0))
    }
}

impl Serialize for Selector {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Selector {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let bytes = hex::decode(text.strip_prefix("0x").unwrap_or(&text))
            .map_err(serde::de::Error::custom)?;
        let array: [u8; 4] = bytes
            .try_into()
            .map_err(|_| serde::de::Error::custom("a selector is 4 bytes"))?;
        Ok(Self(array))
    }
}

/// Selectors the dispatcher compares call data against.
///
/// Matches the shapes solc emits:
///
/// - `PUSH4 sel EQ` (legacy code generator) and `PUSH4 sel DUP2 EQ` (optimizer
///   and via-IR), anywhere in the code.
/// - Selectors with leading zero bytes, which the optimizer pushes with a
///   shorter `PUSH1`..`PUSH3` (for example `PUSH3 0xfdd58e` for ERC-1155
///   `balanceOf(address,uint256)`, `0x00fdd58e`). Short pushes are common
///   outside dispatchers, so these count only in the full dispatcher shape:
///   `DUP1 PUSHn sel EQ PUSHm dest JUMPI` or `PUSHn sel DUP2 EQ PUSHm dest JUMPI`.
///
/// `PUSH4` constants used with `GT`/`LT` are binary-search pivots, not
/// functions, and are skipped. A linear sweep can also pick up a `PUSH4 … EQ`
/// that is not in the dispatcher, so treat the result as what the code
/// compares against, not a verified ABI.
#[must_use]
pub fn dispatcher_selectors(code: &[u8]) -> Vec<Selector> {
    let ins: Vec<Instruction<'_>> = instructions(code).collect();
    let opcode = |i: usize| ins.get(i).map(|n| n.opcode);
    let is_push = |i: usize| opcode(i).is_some_and(|o| (op::PUSH1..=op::PUSH32).contains(&o));
    let mut found = BTreeSet::new();
    for (i, cur) in ins.iter().enumerate() {
        let width = match cur.opcode {
            o if (op::PUSH1..=op::PUSH4).contains(&o) => usize::from(o - op::PUSH1 + 1),
            _ => continue,
        };
        if cur.data.len() != width {
            continue; // truncated push at the end of the code
        }
        // Index of the EQ, if the push is compared at all.
        let eq_at = if opcode(i + 1) == Some(op::EQ) {
            i + 1
        } else if opcode(i + 1) == Some(op::DUP2) && opcode(i + 2) == Some(op::EQ) {
            i + 2
        } else {
            continue;
        };
        let accepted = if width == 4 {
            true
        } else {
            // A short push is a selector only inside a dispatcher branch.
            let duplicated_selector = eq_at == i + 2 || (i > 0 && opcode(i - 1) == Some(op::DUP1));
            duplicated_selector && is_push(eq_at + 1) && opcode(eq_at + 2) == Some(op::JUMPI)
        };
        if accepted {
            let mut sel = [0u8; 4];
            sel[4 - width..].copy_from_slice(cur.data);
            found.insert(Selector(sel));
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm;

    #[test]
    fn selector_of_a_signature() {
        // The ERC-20 `transfer` selector every block explorer shows.
        assert_eq!(
            Selector::of("transfer(address,uint256)").to_string(),
            "0xa9059cbb"
        );
    }

    #[test]
    fn finds_legacy_dispatcher_entries() {
        let code = asm::dispatcher(&[[0xa9, 0x05, 0x9c, 0xbb], [0x09, 0x5e, 0xa7, 0xb3]]);
        let found = dispatcher_selectors(&code);
        assert_eq!(
            found,
            vec![
                Selector([0x09, 0x5e, 0xa7, 0xb3]),
                Selector([0xa9, 0x05, 0x9c, 0xbb])
            ]
        );
    }

    #[test]
    fn finds_optimizer_shaped_entries() {
        let mut code = asm::push4([1, 2, 3, 4]);
        code.extend([op::DUP2, op::EQ]);
        assert_eq!(dispatcher_selectors(&code), vec![Selector([1, 2, 3, 4])]);
    }

    #[test]
    fn skips_binary_search_pivots() {
        const GT: u8 = 0x11;
        let mut code = asm::push4([0x70, 0xa0, 0x82, 0x31]);
        code.push(GT);
        assert!(dispatcher_selectors(&code).is_empty());
    }

    #[test]
    fn ignores_push4_inside_other_push_data() {
        // PUSH5 whose data happens to contain 0x63 (PUSH4) and 0x14 (EQ).
        let code = [0x64, 0x63, 0x01, 0x02, 0x03, 0x04, 0x14];
        assert!(dispatcher_selectors(&code).is_empty());
    }

    #[test]
    fn finds_selectors_with_leading_zero_bytes_in_dispatcher_branches() {
        // DUP1 PUSH3 0xfdd58e EQ PUSH2 0x01de JUMPI, as in a deployed ERC-1155.
        let code = [
            op::DUP1,
            0x62,
            0xfd,
            0xd5,
            0x8e,
            op::EQ,
            0x61,
            0x01,
            0xde,
            op::JUMPI,
        ];
        assert_eq!(
            dispatcher_selectors(&code),
            vec![Selector::of("balanceOf(address,uint256)")]
        );
        // Optimizer shape with a short push.
        let code = [
            0x62,
            0xa7,
            0x18,
            0xa9,
            op::DUP2,
            op::EQ,
            0x61,
            0x01,
            0x00,
            op::JUMPI,
        ];
        assert_eq!(
            dispatcher_selectors(&code),
            vec![Selector::of(
                "liquidationCall(address,address,address,uint256,bool)"
            )]
        );
    }

    #[test]
    fn short_pushes_outside_a_dispatcher_branch_are_not_selectors() {
        // PUSH1 0x20 EQ: a length check, not a function.
        assert!(dispatcher_selectors(&[op::PUSH1, 0x20, op::EQ]).is_empty());
        // Compared and duplicated, but not followed by a jump.
        assert!(dispatcher_selectors(&[op::DUP1, op::PUSH1, 0x20, op::EQ, op::STOP]).is_empty());
    }

    #[test]
    fn serializes_as_hex() {
        let s = Selector([0xa9, 0x05, 0x9c, 0xbb]);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(json, "\"0xa9059cbb\"");
        assert_eq!(serde_json::from_str::<Selector>(&json).unwrap(), s);
    }
}
