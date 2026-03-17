//! Protocol registry types and interfaces.
//!
//! STEP 1 SCAFFOLD ONLY:
//! - No loading logic.
//! - No I/O.
//! - No behavior changes.
//! This module defines types that future phases can use for enrichment
//! at L5–L6 without affecting L0–L4 value-flow.

use alloy_primitives::Address;

/// Stable identifier for a protocol entity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProtocolId(pub String);

/// High-level category for a protocol, mirroring the roadmap spec.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProtocolCategory {
    DexRouter,
    Aggregator,
    Bridge,
    Lending,
    Lst,
    Vault,
    Perps,
    NftMarketplace,
    Infra,
    Unknown,
}

/// A protocol with a set of on-chain contracts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Protocol {
    pub id: ProtocolId,
    pub name: String,
    pub category: ProtocolCategory,
    pub contracts: Vec<Address>,
}

/// Lightweight view returned from lookups, decoupled from storage details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolInfo {
    pub id: ProtocolId,
    pub name: String,
    pub category: ProtocolCategory,
}

/// Interface for any registry implementation.
/// STEP 1: trait only, no concrete implementation.
pub trait ProtocolRegistry {
    /// Returns protocol information for a contract address, if present.
    fn lookup_protocol(&self, contract: &Address) -> Option<ProtocolInfo>;
}

