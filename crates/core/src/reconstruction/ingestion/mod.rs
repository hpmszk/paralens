use alloy_primitives::B256;
use async_trait::async_trait;

use crate::l1_evidence::BalanceDiff;
use crate::reconstruction::boundary::RawTransaction;
use crate::reconstruction::error::ReconstructionError;
use crate::reconstruction::trace_rpc::{NormalizedCallFrame, ProviderId};

pub mod chainnodes;
pub mod fixture;
pub mod hypersync;

pub use chainnodes::ChainnodesProvider;
pub use fixture::FixtureProvider;
pub use hypersync::HyperSyncProvider;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChainId {
    Ethereum,
    Base,
    Arbitrum,
    Optimism,
    Polygon,
    Other(u64),
}

impl ChainId {
    pub fn as_u64(self) -> u64 {
        match self {
            Self::Ethereum => 1,
            Self::Base => 8453,
            Self::Arbitrum => 42161,
            Self::Optimism => 10,
            Self::Polygon => 137,
            Self::Other(id) => id,
        }
    }

    /// Map a numeric EVM chain id onto the enum.
    #[must_use]
    pub fn from_u64(id: u64) -> Self {
        match id {
            1 => Self::Ethereum,
            8453 => Self::Base,
            42161 => Self::Arbitrum,
            10 => Self::Optimism,
            137 => Self::Polygon,
            other => Self::Other(other),
        }
    }

    /// Stable lowercase slug used for fixture `chain` strings and cache-path
    /// segmentation. Numeric for chains without a named variant.
    #[must_use]
    pub fn slug(self) -> String {
        match self {
            Self::Ethereum => "ethereum".to_string(),
            Self::Base => "base".to_string(),
            Self::Arbitrum => "arbitrum".to_string(),
            Self::Optimism => "optimism".to_string(),
            Self::Polygon => "polygon".to_string(),
            Self::Other(id) => id.to_string(),
        }
    }

    /// Parse a chain from a name (`ethereum`, `base`, …) or a numeric id
    /// (`1`, `8453`, …). The single source of truth for `--chain` parsing so
    /// every binary and the corpus agree on the accepted spellings.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        Some(match normalized.as_str() {
            "ethereum" | "mainnet" | "eth" => Self::Ethereum,
            "base" => Self::Base,
            "arbitrum" | "arb" => Self::Arbitrum,
            "optimism" | "op" => Self::Optimism,
            "polygon" | "matic" => Self::Polygon,
            other => Self::from_u64(other.parse().ok()?),
        })
    }

    /// Default Envio HyperSync endpoint for the chain. Overridable via
    /// `HYPERSYNC_URL`; the wallet engine streams tx/logs/traces from here.
    #[must_use]
    pub fn default_hypersync_url(self) -> &'static str {
        match self {
            Self::Ethereum => "https://eth-traces.hypersync.xyz",
            Self::Base => "https://base-traces.hypersync.xyz",
            Self::Arbitrum => "https://arbitrum.hypersync.xyz",
            Self::Optimism => "https://optimism.hypersync.xyz",
            Self::Polygon => "https://polygon.hypersync.xyz",
            // No sensible default for an unnamed chain; fall back to Ethereum
            // so callers that never set HYPERSYNC_URL still get a valid URL.
            Self::Other(_) => "https://eth-traces.hypersync.xyz",
        }
    }
}

#[async_trait]
pub trait ChainProvider: Send + Sync {
    fn chain_id(&self) -> ChainId;
    fn provider_id(&self) -> ProviderId;
    async fn fetch_transaction(&self, tx_hash: B256)
        -> Result<RawTransaction, ReconstructionError>;
    async fn fetch_trace(&self, tx_hash: B256) -> Result<NormalizedCallFrame, ReconstructionError>;

    /// Ground-truth native balance diffs (Geth `prestateTracer`, `diffMode`).
    ///
    /// HyperSync cannot serve prestate, so providers backed solely by it return `Ok(None)`.
    /// Consumed only by L6 economics to guard fee-on-transfer / rebasing valuations
    /// (see `append_balance_diff_refusals`); it never changes intent/motif classification.
    async fn fetch_prestate_diff(
        &self,
        _tx_hash: B256,
    ) -> Result<Option<BalanceDiff>, ReconstructionError> {
        Ok(None)
    }
}
