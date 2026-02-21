//! Engine configuration for optional Layer 4 behavior: external boundary, gas payer.

use std::collections::HashSet;

use alloy_primitives::Address;

/// Optional configuration for primitive detection (L4) and flow interpretation.
#[derive(Clone, Debug, Default)]
pub struct EngineConfig {
    /// When set, only addresses in this set are considered "external" (e.g. user-facing).
    pub external_boundary: Option<HashSet<Address>>,

    /// Gas payer (e.g. relayer in meta-tx). When set, downstream can isolate relayer flow
    /// from user flow so gas refund is not merged with user's Exchange/other primitives.
    /// Typically set to `raw_tx.from` when detecting meta-transactions.
    pub gas_payer: Option<Address>,
}

impl EngineConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_gas_payer(mut self, addr: Address) -> Self {
        self.gas_payer = Some(addr);
        self
    }

    pub fn with_external_boundary(mut self, addrs: HashSet<Address>) -> Self {
        self.external_boundary = Some(addrs);
        self
    }
}
