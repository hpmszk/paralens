//! Engine configuration for optional Layer 4 behavior: external boundary, gas payer.

use std::collections::HashSet;

use alloy_primitives::Address;

/// Optional configuration for primitive detection (L4) and flow interpretation.
/// When not set, engine uses default behavior (no boundary or gas-payer isolation).
#[derive(Clone, Debug, Default)]
pub struct EngineConfig {
    /// When set, only addresses in this set are considered "external" (e.g. user-facing).
    /// Used to tag or filter primitives so protocol-internal accounting is not collapsed.
    /// See issue #33.
    pub external_boundary: Option<HashSet<Address>>,

    /// When set (e.g. to tx.from), used to isolate relayer/gas-payer flow from user flow
    /// in meta-txs so gas refund is not merged with user primitives. See issue #34.
    pub gas_payer: Option<Address>,
}

impl EngineConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_external_boundary(mut self, addrs: HashSet<Address>) -> Self {
        self.external_boundary = Some(addrs);
        self
    }

    pub fn with_gas_payer(mut self, addr: Address) -> Self {
        self.gas_payer = Some(addr);
        self
    }
}
