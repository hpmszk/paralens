//! Curated set of execution-layer **infrastructure** addresses — block builders,
//! coinbase/fee recipients, and similar protocol plumbing — used to keep
//! block-inclusion payments out of economic counterparty/cluster analysis.
//!
//! This is distinct from both the contract-semantic registry
//! (`ethereum_v1.yaml` / `resolver.rs`, which describes *protocol* contracts and
//! their [`ContractRole`](super::types::ContractRole)) and the reputational set
//! ([`flagged.rs`](super::flagged), which attributes exploiters/drainers). The
//! addresses here are neither protocol contracts nor reputationally tagged: they
//! are the EOAs/recipients that receive `coinbase` (priority-fee / MEV) payments
//! for including a block. ETH sent to them is a *block-inclusion payment*, not a
//! value distribution to an economic recipient, so the analysis layers treat them
//! as infrastructure (excluded from counterparty/cluster fan-out) and label them
//! in reports.
//!
//! Entries come from public attribution sources (Etherscan name tags / ENS) and
//! are verified before landing here. Address keys MUST be lowercase, 0x-prefixed.

/// Role of an execution-infrastructure address. Kept small and additive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfraRole {
    /// An Ethereum block builder / its coinbase (fee-recipient) address. ETH
    /// received here is a priority-fee / MEV block-inclusion payment.
    BlockBuilder,
}

impl InfraRole {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            InfraRole::BlockBuilder => "Block Builder",
        }
    }
}

/// A public infrastructure attribution for an address.
#[derive(Debug, Clone, Copy)]
pub struct InfraTag {
    /// Human-facing label, e.g. "Titan Builder".
    pub label: &'static str,
    /// Coarse infrastructure role.
    pub role: InfraRole,
    /// Where the attribution comes from, e.g. "Etherscan name tag (MEV Builder)".
    pub source: &'static str,
}

/// Curated execution-infrastructure addresses. Lowercase keys.
///
/// Block builders / coinbase recipients. Each label is verified against the
/// Etherscan public name tag before being added.
const INFRA: &[(&str, InfraTag)] = &[
    (
        "0x4838b106fce9647bdf1e7877bf73ce8b0bad5f97",
        InfraTag {
            label: "Titan Builder",
            role: InfraRole::BlockBuilder,
            source: "Etherscan name tag (MEV Builder) · titanbuilder.eth",
        },
    ),
    (
        "0x95222290dd7278aa3ddd389cc1e1d165cc4bafe5",
        InfraTag {
            label: "beaverbuild",
            role: InfraRole::BlockBuilder,
            source: "Etherscan name tag (MEV Builder)",
        },
    ),
    (
        "0xdadb0d80178819f2319190d340ce9a924f783711",
        InfraTag {
            label: "BuilderNet",
            role: InfraRole::BlockBuilder,
            source: "Etherscan name tag (MEV Builder) · buildernet.eth",
        },
    ),
];

/// Return the infrastructure attribution for an address, if it is known.
///
/// Accepts any case / optional `0x` prefix; matching is case-insensitive.
#[must_use]
pub fn infra_label(addr: &str) -> Option<InfraTag> {
    let norm = normalize(addr);
    INFRA
        .iter()
        .find(|(key, _)| *key == norm)
        .map(|(_, tag)| *tag)
}

/// Is this address known execution infrastructure (a block builder / coinbase
/// recipient)? When true, ETH sent to it is a block-inclusion payment and the
/// address should be excluded from economic counterparty/cluster analysis.
#[must_use]
pub fn is_infrastructure_address(addr: &str) -> bool {
    infra_label(addr).is_some()
}

/// Is this address a known block builder / coinbase recipient?
#[must_use]
pub fn is_block_builder(addr: &str) -> bool {
    matches!(infra_label(addr), Some(tag) if tag.role == InfraRole::BlockBuilder)
}

fn normalize(addr: &str) -> String {
    let t = addr.trim();
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    format!("0x{}", t.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_case_insensitively_with_and_without_prefix() {
        // Checksummed
        assert!(is_infrastructure_address(
            "0x4838B106FCe9647Bdf1E7877BF73cE8B0BAD5f97"
        ));
        // Lowercase
        assert!(is_infrastructure_address(
            "0x4838b106fce9647bdf1e7877bf73ce8b0bad5f97"
        ));
        // No prefix
        assert!(is_infrastructure_address(
            "4838B106FCe9647Bdf1E7877BF73cE8B0BAD5f97"
        ));
        let tag = infra_label("0x4838B106FCe9647Bdf1E7877BF73cE8B0BAD5f97").unwrap();
        assert_eq!(tag.label, "Titan Builder");
        assert_eq!(tag.role, InfraRole::BlockBuilder);
    }

    #[test]
    fn all_known_builders_resolve() {
        for addr in [
            "0x4838b106fce9647bdf1e7877bf73ce8b0bad5f97",
            "0x95222290dd7278aa3ddd389cc1e1d165cc4bafe5",
            "0xdadb0d80178819f2319190d340ce9a924f783711",
        ] {
            assert!(is_block_builder(addr), "{addr} should be a block builder");
        }
    }

    #[test]
    fn unknown_returns_none() {
        assert!(infra_label("0x0000000000000000000000000000000000000000").is_none());
        assert!(!is_infrastructure_address(
            "0x0000000000000000000000000000000000000000"
        ));
    }
}
