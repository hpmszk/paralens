//! L4 registry infrastructure.

pub mod conflict;
pub mod discovery;
pub mod flagged;
pub mod hash;
pub mod loader;
pub mod resolver;
pub mod types;

pub use conflict::detect_conflicts;
pub use discovery::DiscoveryCache;
pub use flagged::{flagged_label, is_flagged, FlaggedCategory, FlaggedTag};
pub use hash::compute_snapshot_id;
pub use loader::load_registry_from_yaml;
pub use resolver::{RegistryResolver, RegistryResolverImpl};
pub use types::*;
