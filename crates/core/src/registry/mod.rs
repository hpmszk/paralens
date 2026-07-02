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
