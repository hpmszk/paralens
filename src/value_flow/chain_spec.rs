//! Chain-level semantic boundary for L3: bytecode fingerprints and authoritative code lookups.
//!
/// L3 does **not** use protocol selectors beyond this sealed surface (see §2 P5).

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256};

#[derive(Debug, Clone)]
pub struct ChainSpec {
    /// Authorized wrapped-native bytecode digests (`extcodehash` semantics).
    pub wrapped_native_codehashes: BTreeSet<B256>,
    /// If an address has no recorded codehash entry, wrapped-native identity closes as **reject**
    /// (§8.2: fail-closed).
    pub codehash_by_address: BTreeMap<Address, B256>,
}

impl Default for ChainSpec {
    fn default() -> Self {
        Self {
            wrapped_native_codehashes: BTreeSet::new(),
            codehash_by_address: BTreeMap::new(),
        }
    }
}

impl ChainSpec {
    #[must_use]
    pub fn codehash_at(&self, address: Address) -> Option<B256> {
        self.codehash_by_address.get(&address).copied()
    }

    #[must_use]
    pub fn is_wrapped_native_bytecode(&self, address: Address) -> bool {
        match self.codehash_at(address) {
            Some(h) => self.wrapped_native_codehashes.contains(&h),
            None => false,
        }
    }
}
