//! Engine configuration for optional Layer 4 behavior: external boundary.

use std::collections::HashSet;

use alloy_primitives::Address;

/// Optional configuration for primitive detection (L4) and flow interpretation.
/// When not set, engine uses default behavior (no external-boundary tagging).
#[derive(Clone, Debug, Default)]
pub struct EngineConfig {
    /// When set, only addresses in this set are considered "external" (e.g. user-facing).
    /// Used to tag or filter primitives so protocol-internal accounting is not collapsed.
    /// issue #33.
    pub external_boundary: Option<HashSet<Address>>,
}

impl EngineConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_external_boundary(mut self, addrs: HashSet<Address>) -> Self {
        self.external_boundary = Some(addrs);
        self
    }
}
