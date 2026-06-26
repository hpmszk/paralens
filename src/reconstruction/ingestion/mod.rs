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
