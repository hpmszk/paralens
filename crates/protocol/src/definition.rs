//! `ProtocolDefinition` — a named protocol as a set of contracts.
//!
//! A protocol is identified by its registry protocol id (e.g. `"morpho_blue"`)
//! and materializes to the set of contract addresses that belong to it. All
//! protocol-scoped aggregation queries and reports are built from this.

use alloy_primitives::Address;
use paralens::registry::RegistryResolverImpl;

/// The registry protocol string, e.g. `"morpho_blue"` (matches
/// `ContractEntry.protocol`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProtocolId(pub String);

impl ProtocolId {
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A protocol as an aggregation target: its id, a human name, the chain, and the
/// contract set that defines "activity touching this protocol".
#[derive(Debug, Clone)]
pub struct ProtocolDefinition {
    pub id: ProtocolId,
    pub name: String,
    pub chain_id: u64,
    pub contracts: Vec<Address>,
}

impl ProtocolDefinition {
    #[must_use]
    pub fn new(
        id: ProtocolId,
        name: impl Into<String>,
        chain_id: u64,
        contracts: Vec<Address>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            chain_id,
            contracts,
        }
    }

    /// Lowercase `0x`-prefixed hex of each contract — the form HyperSync address
    /// filters expect.
    #[must_use]
    pub fn contract_hex(&self) -> Vec<String> {
        self.contracts.iter().map(|a| format!("{a:#x}")).collect()
    }

    /// Materialize a protocol from the registry: its contract set is every
    /// contract registered under `id` on `chain_id`.
    #[must_use]
    pub fn from_registry(
        registry: &RegistryResolverImpl,
        id: ProtocolId,
        name: impl Into<String>,
        chain_id: u64,
    ) -> Self {
        let contracts = registry
            .contracts_by_protocol(chain_id, id.as_str())
            .into_iter()
            .map(|entry| entry.address)
            .collect();
        Self::new(id, name, chain_id, contracts)
    }

    /// Morpho Blue on Ethereum mainnet, from the embedded registry.
    #[must_use]
    pub fn morpho(registry: &RegistryResolverImpl) -> Self {
        Self::from_registry(registry, ProtocolId::new("morpho_blue"), "Morpho Blue", 1)
    }

    /// Whether `address` (any case) is one of this protocol's contracts.
    #[must_use]
    pub fn contains(&self, address: &str) -> bool {
        let needle = address.trim().to_ascii_lowercase();
        self.contract_hex().iter().any(|c| *c == needle)
    }
}
