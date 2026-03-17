//! Counterparty classification helpers.
//!
//! Optional, registry-backed enrichment that remains offline-capable.
//! This module does not perform RPC; it only uses local metadata.

use alloy_primitives::Address;

use crate::registry::{ProtocolCategory, ProtocolInfo, ProtocolRegistry};

/// High-level counterparty type used for enrichment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CounterpartyType {
    /// Default when no information is available.
    Unknown,
    /// Address is known to belong to a protocol in the registry.
    Protocol,
    /// End-user or bot EOA; requires RPC in the future.
    Eoa,
    /// Smart contract without protocol attribution; requires RPC in the future.
    Contract,
}

/// Enriched counterparty info for a given address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterpartyInfo {
    pub address: Address,
    pub ty: CounterpartyType,
    pub protocol: Option<ProtocolInfo>,
}

/// Classify an address using only the protocol registry.
///
/// This keeps classification offline-capable. Distinguishing EOA vs Contract
/// without RPC is deferred to a later phase.
pub fn classify_with_registry<R: ProtocolRegistry>(
    addr: Address,
    registry: Option<&R>,
) -> CounterpartyInfo {
    if let Some(reg) = registry {
        if let Some(info) = reg.lookup_protocol(&addr) {
            return CounterpartyInfo {
                address: addr,
                ty: CounterpartyType::Protocol,
                protocol: Some(info),
            };
        }
    }

    CounterpartyInfo {
        address: addr,
        ty: CounterpartyType::Unknown,
        protocol: None,
    }
}

/// Convenience helper to derive a coarse label for protocol category.
pub fn protocol_category_label(info: &ProtocolInfo) -> &'static str {
    match info.category {
        ProtocolCategory::DexRouter => "DexRouter",
        ProtocolCategory::Aggregator => "Aggregator",
        ProtocolCategory::Bridge => "Bridge",
        ProtocolCategory::Lending => "Lending",
        ProtocolCategory::Lst => "LST",
        ProtocolCategory::Vault => "Vault",
        ProtocolCategory::Perps => "Perps",
        ProtocolCategory::NftMarketplace => "NftMarketplace",
        ProtocolCategory::Infra => "Infra",
        ProtocolCategory::Unknown => "Unknown",
    }
}

