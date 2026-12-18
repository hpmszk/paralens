//! Per-run ephemeral registry discovery.

use std::collections::BTreeMap;

use alloy_primitives::{Address, B256};

use crate::registry::resolver::{RegistryResolver, RegistryResolverImpl};
use crate::registry::types::RegistryEvidenceRef;

/// Transient contract discovery cache for one analysis run or transaction.
pub struct DiscoveryCache<'a> {
    resolver: &'a RegistryResolverImpl,
    cache: BTreeMap<(u64, Address), Vec<RegistryEvidenceRef>>,
}

impl<'a> DiscoveryCache<'a> {
    /// Create an empty discovery cache over an immutable resolver.
    #[must_use]
    pub fn new(resolver: &'a RegistryResolverImpl) -> Self {
        Self {
            resolver,
            cache: BTreeMap::new(),
        }
    }

    /// Discover temporary registry evidence for an observed contract address.
    ///
    /// Matches are cached for the lifetime of this cache and are not written
    /// back into the registry snapshot.
    pub fn discover_contract(
        &mut self,
        chain_id: u64,
        address: Address,
        created_by_factory: Option<Address>,
        codehash: Option<B256>,
        at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        if let Some(cached) = self.cache.get(&(chain_id, address)) {
            return cached.clone();
        }

        let mut evidence = self.resolver.resolve_contract(chain_id, address, at_block);

        if evidence.is_empty() {
            if let Some(factory) = created_by_factory {
                evidence = self
                    .resolver
                    .resolve_factory_child(chain_id, factory, address, codehash, at_block);
            }
        }

        if evidence.is_empty() {
            if let Some(codehash) = codehash {
                evidence = self.resolver.resolve_codehash(codehash, at_block);
            }
        }

        evidence.sort();
        evidence.dedup();
        self.cache.insert((chain_id, address), evidence.clone());
        evidence
    }

    /// Return all cached ephemeral matches.
    #[must_use]
    pub fn cached(&self) -> &BTreeMap<(u64, Address), Vec<RegistryEvidenceRef>> {
        &self.cache
    }
}
