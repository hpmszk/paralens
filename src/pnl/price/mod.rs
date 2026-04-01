//! Layer 7 — Price engine: trait, quote, error, and sub-module re-exports.

pub mod cache;
pub mod constants;
pub mod decimals;
pub mod dex_v2;
pub mod dex_v3;
pub mod eth_anchor;
pub mod pool_address;
pub mod pool_depth;
pub mod resolver;
pub mod rpc;
pub mod stablecoin;
pub mod token_safety;
pub mod wrapped;

pub use cache::PriceCache;
pub use resolver::LayeredPriceResolver;

use crate::engine::AssetId;
use crate::pnl::types::{PriceSource, ValuationMethod};

// ---------------------------------------------------------------------------
// PriceQuote
// ---------------------------------------------------------------------------

/// A single price observation at a specific block, fully auditable.
#[derive(Clone, Debug, PartialEq)]
pub struct PriceQuote {
    pub price_usd: f64,
    pub confidence: f64,
    pub source: PriceSource,
    pub method: ValuationMethod,
    pub block_number: u64,
    pub block_timestamp: u64,
    /// keccak256(asset || block || price_bytes || source) — guarantees reproducibility.
    pub snapshot_hash: [u8; 32],
    pub decimals: u8,
    pub decimals_assumed: bool,
}

// ---------------------------------------------------------------------------
// PriceError
// ---------------------------------------------------------------------------

/// Errors that can occur during price resolution.
#[derive(Debug, thiserror::Error)]
pub enum PriceError {
    #[error("RPC call failed: {0}")]
    Rpc(String),
    #[error("No pool found for asset")]
    NoPool,
    #[error("Liquidity below minimum threshold")]
    InsufficientLiquidity,
    #[error("Token decimals unavailable or invalid")]
    BadDecimals,
    #[error("Asset is unpriced")]
    Unpriced,
    #[error("ETH/USD anchor unavailable: {0}")]
    NoEthAnchor(String),
    #[error("{0}")]
    Other(String),
}

// ---------------------------------------------------------------------------
// PriceProvider trait
// ---------------------------------------------------------------------------

/// Async trait for resolving a USD price at a specific block.
///
/// Implementations must be deterministic: the same `(asset, block_number)` must
/// always yield the same `PriceQuote` given the same on-chain state.
#[async_trait::async_trait]
pub trait PriceProvider: Send + Sync {
    async fn price_at_block(
        &self,
        asset: &AssetId,
        block_number: u64,
    ) -> Result<PriceQuote, PriceError>;
}

/// Optional trait for pool depth (liquidity) estimation.
/// Used by execution quality for liquidity utilization ratio.
#[async_trait::async_trait]
pub trait PoolDepthProvider: Send + Sync {
    async fn pool_depth_usd(
        &self,
        token_a: alloy_primitives::Address,
        token_b: alloy_primitives::Address,
        block_number: u64,
    ) -> Option<f64>;
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build snapshot_hash = keccak256(asset_bytes || block_be || price_le || source_disc).
pub fn build_snapshot_hash(
    asset: &AssetId,
    block_number: u64,
    price_usd: f64,
    source: PriceSource,
) -> [u8; 32] {
    use crate::engine::keccak256;
    let mut buf = Vec::with_capacity(64);
    match asset {
        AssetId::NativeEth => buf.push(0),
        AssetId::Erc20(a) => {
            buf.push(1);
            buf.extend_from_slice(a.as_slice());
        }
        AssetId::Nft(a, id) => {
            buf.push(2);
            buf.extend_from_slice(a.as_slice());
            buf.extend_from_slice(&id.to_be_bytes::<32>());
        }
        AssetId::Erc1155(a, id) => {
            buf.push(3);
            buf.extend_from_slice(a.as_slice());
            buf.extend_from_slice(&id.to_be_bytes::<32>());
        }
    }
    buf.extend_from_slice(&block_number.to_be_bytes());
    buf.extend_from_slice(&price_usd.to_le_bytes());
    buf.push(source as u8);
    keccak256(&buf)
}
