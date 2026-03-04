//! Block-level price snapshot cache for deterministic replay.

use std::collections::HashMap;
use tokio::sync::Mutex;

use super::rpc::RpcClient;
use super::PriceError;
use super::PriceQuote;
use crate::engine::AssetId;

/// Thread-safe price cache. All entries are keyed at block granularity.
pub struct PriceCache {
    /// (AssetId, block_number) -> PriceQuote
    quotes: Mutex<HashMap<(AssetId, u64), PriceQuote>>,
    /// block_number -> timestamp (one per block)
    timestamps: Mutex<HashMap<u64, u64>>,
    /// token address -> decimals (immutable per token)
    eth_usd: Mutex<HashMap<u64, f64>>,
}

impl PriceCache {
    pub fn new() -> Self {
        Self {
            quotes: Mutex::new(HashMap::new()),
            timestamps: Mutex::new(HashMap::new()),
            eth_usd: Mutex::new(HashMap::new()),
        }
    }

    // -- quote cache --

    pub async fn get_quote(&self, asset: &AssetId, block: u64) -> Option<PriceQuote> {
        self.quotes.lock().await.get(&(*asset, block)).cloned()
    }

    pub async fn set_quote(&self, asset: AssetId, block: u64, quote: PriceQuote) {
        self.quotes.lock().await.insert((asset, block), quote);
    }

    // -- timestamp cache --

    pub async fn get_or_fetch_timestamp(
        &self,
        rpc: &RpcClient,
        block_number: u64,
    ) -> Result<u64, PriceError> {
        {
            let guard = self.timestamps.lock().await;
            if let Some(&ts) = guard.get(&block_number) {
                return Ok(ts);
            }
        }
        let ts = rpc.block_timestamp(block_number).await?;
        self.timestamps.lock().await.insert(block_number, ts);
        Ok(ts)
    }

    pub async fn get_timestamp(&self, block: u64) -> Option<u64> {
        self.timestamps.lock().await.get(&block).copied()
    }

    // -- ETH/USD anchor cache (per block) --

    pub async fn get_eth_usd(&self, block: u64) -> Option<f64> {
        self.eth_usd.lock().await.get(&block).copied()
    }

    pub async fn set_eth_usd(&self, block: u64, price: f64) {
        self.eth_usd.lock().await.insert(block, price);
    }
}
