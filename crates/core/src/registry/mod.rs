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

/// The Ethereum mainnet registry snapshot, embedded at compile time.
///
/// Embedding (rather than reading `ethereum_v1.yaml` off disk via
/// `CARGO_MANIFEST_DIR`) makes every consumer — including binaries in other
/// workspace crates — independent of the source-tree layout at runtime.
pub const EMBEDDED_ETHEREUM_V1_YAML: &str = include_str!("ethereum_v1.yaml");

/// Load the embedded Ethereum mainnet registry resolver. The one place any binary
/// should get the default registry from; needs no source tree or env at runtime.
pub fn load_embedded_ethereum_registry() -> anyhow::Result<RegistryResolverImpl> {
    let snapshot = load_registry_from_slice(
        EMBEDDED_ETHEREUM_V1_YAML.as_bytes(),
        "embedded ethereum_v1.yaml",
    )?;
    Ok(RegistryResolverImpl::new(snapshot))
}
