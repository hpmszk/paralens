//! Hashes that group copies of the same contract.

use paralens_verify::determinism::content_id_bytes;
use paralens_verify::ContentId;
use serde::{Deserialize, Serialize};

use crate::disasm::{instructions, op};
use crate::metadata;

/// Two hashes over runtime code, both with the metadata tail removed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fingerprint {
    /// The executable code, byte for byte. Equal for redeployments of the
    /// same build, whatever their metadata.
    pub exact: ContentId,
    /// The opcode sequence with every push value dropped. Equal for builds
    /// that differ only in constants and immutables (addresses, fees, owners
    /// baked in at deploy time): the usual shape of a copied contract.
    /// Code whose first instruction halts (STOP or INVALID) never runs
    /// anything after it, so its skeleton is that opcode alone: data stored
    /// as "code" groups as one shape instead of one shape per blob.
    pub skeleton: ContentId,
}

impl Fingerprint {
    #[must_use]
    pub fn of(code: &[u8]) -> Self {
        let body = metadata::split(code).code;
        let mut opcodes: Vec<u8> = instructions(body).map(|i| i.opcode).collect();
        if matches!(opcodes.first(), Some(&(op::STOP | op::INVALID))) {
            opcodes.truncate(1);
        }
        Self {
            exact: content_id_bytes(body),
            skeleton: content_id_bytes(&opcodes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_owner(owner: [u8; 4]) -> Vec<u8> {
        let mut code = vec![op::PUSH4];
        code.extend(owner);
        code.extend([op::DUP1, op::STOP]);
        code
    }

    #[test]
    fn constants_change_exact_but_not_skeleton() {
        let a = Fingerprint::of(&with_owner([1, 1, 1, 1]));
        let b = Fingerprint::of(&with_owner([2, 2, 2, 2]));
        assert_ne!(a.exact, b.exact);
        assert_eq!(a.skeleton, b.skeleton);
    }

    #[test]
    fn code_that_halts_at_entry_has_one_skeleton() {
        // Seen on Ethereum 2026-12-12: 6,597 max-size contracts, each 0x00
        // followed by random bytes, gave 6,595 one-member feed groups.
        let a = Fingerprint::of(&[op::STOP, 0x60, 0x01, 0x56, 0x5b]);
        let b = Fingerprint::of(&[op::STOP, 0x7f, 0xaa]);
        let c = Fingerprint::of(&[op::INVALID, 0x01]);
        assert_ne!(a.exact, b.exact);
        assert_eq!(a.skeleton, b.skeleton);
        assert_ne!(a.skeleton, c.skeleton);
        // Code that runs first and stops later keeps its whole skeleton.
        assert_ne!(
            Fingerprint::of(&[op::DUP1, op::STOP, 0x01]).skeleton,
            Fingerprint::of(&[op::DUP1, op::STOP, 0x02]).skeleton
        );
    }

    #[test]
    fn different_logic_changes_both() {
        let a = Fingerprint::of(&with_owner([1, 1, 1, 1]));
        let b = Fingerprint::of(&[op::DUP1, op::STOP]);
        assert_ne!(a.skeleton, b.skeleton);
    }
}
