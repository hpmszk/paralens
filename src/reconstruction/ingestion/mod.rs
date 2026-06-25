use alloy_primitives::B256;
use async_trait::async_trait;

use crate::reconstruction::boundary::RawTransaction;
use crate::reconstruction::error::ReconstructionError;
use crate::reconstruction::trace_rpc::{NormalizedCallFrame, ProviderId};

pub mod chainnodes;
pub mod fixture;

pub use chainnodes::ChainnodesProvider;
pub use fixture::FixtureProvider;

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
}
