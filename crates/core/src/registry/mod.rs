//! L4 registry infrastructure.

pub mod conflict;
pub mod discovery;
pub mod flagged;
pub mod hash;
pub mod infra;
pub mod loader;
pub mod resolver;
pub mod types;

pub use conflict::detect_conflicts;
pub use discovery::DiscoveryCache;
pub use flagged::{flagged_label, is_flagged, FlaggedCategory, FlaggedTag};
pub use hash::compute_snapshot_id;
pub use infra::{infra_label, is_block_builder, is_infrastructure_address, InfraRole, InfraTag};
pub use loader::{load_registry_from_slice, load_registry_from_yaml};
pub use resolver::{RegistryResolver, RegistryResolverImpl};
pub use types::*;

/// The embedded registry snapshot, compiled in at build time.
///
/// Despite the `ethereum_v1` file name (kept for history), this snapshot is
/// **multi-chain**: every contract / asset-relation / factory entry carries its
/// own `chain_id`, and the resolver filters by chain at lookup time. Event and
/// selector entries are chain-agnostic (keyed by `topic0` / selector), so they
/// serve every chain from one copy. Embedding (rather than reading the YAML off
/// disk via `CARGO_MANIFEST_DIR`) makes every consumer — including binaries in
/// other workspace crates — independent of the source-tree layout at runtime.
pub const EMBEDDED_REGISTRY_YAML: &str = include_str!("ethereum_v1.yaml");

/// Back-compat alias for the embedded registry bytes.
pub const EMBEDDED_ETHEREUM_V1_YAML: &str = EMBEDDED_REGISTRY_YAML;

/// Load the embedded multi-chain registry resolver. The one place any binary
/// should get the default registry from; needs no source tree or env at
/// runtime. Because the resolver filters by `chain_id`, the same resolver
/// serves Ethereum, Base, and every other chain present in the snapshot.
pub fn load_embedded_registry() -> anyhow::Result<RegistryResolverImpl> {
    let snapshot =
        load_registry_from_slice(EMBEDDED_REGISTRY_YAML.as_bytes(), "embedded registry yaml")?;
    Ok(RegistryResolverImpl::new(snapshot))
}

/// Back-compat alias — the embedded registry is multi-chain, so this is
/// identical to [`load_embedded_registry`].
pub fn load_embedded_ethereum_registry() -> anyhow::Result<RegistryResolverImpl> {
    load_embedded_registry()
}
