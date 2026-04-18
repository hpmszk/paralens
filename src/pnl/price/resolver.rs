//! LayeredPriceResolver: cascading price resolution with quantitative confidence.

use alloy_primitives::Address;

use super::cache::PriceCache;
use super::decimals::DecimalsCache;
use super::dex_v2;
use super::dex_v3;
use super::eth_anchor;
use super::pool_depth;
use super::rpc::RpcClient;
use super::stablecoin;
use super::token_safety::{self, TokenSafetyVerdict};
use super::wrapped;
use super::{build_snapshot_hash, PoolDepthProvider, PriceError, PriceProvider, PriceQuote};
use crate::engine::AssetId;
use crate::pnl::types::{PriceSource, ValuationMethod};

/// Configuration for the price resolver.
pub struct ResolverConfig {
    /// Minimum USD liquidity for a DEX pool to be accepted (default $50k).
    pub min_usd_liquidity: f64,
}

impl Default for ResolverConfig {
    fn default() -> Self {
        Self {
            min_usd_liquidity: 50_000.0,
        }
    }
}

/// Cascading price resolver.  Resolution order:
///
/// 1. Stablecoin peg
/// 2. Wrapped parity (WETH → ETH anchor)
/// 3. Uniswap V3 TWAP (deterministic pool selection)
/// 4. Uniswap V2 reserves (fallback)
/// 5. Derived two-hop (TOKEN/WETH × WETH/USD)
/// 6. Unpriced
pub struct LayeredPriceResolver {
    pub rpc: RpcClient,
    pub cache: PriceCache,
    pub decimals_cache: DecimalsCache,
    pub config: ResolverConfig,
}

impl LayeredPriceResolver {
    pub fn new(rpc_url: &str) -> Self {
        Self {
            rpc: RpcClient::new(rpc_url),
            cache: PriceCache::new(),
            decimals_cache: DecimalsCache::new(),
            config: ResolverConfig::default(),
        }
    }

    pub fn with_config(rpc_url: &str, config: ResolverConfig) -> Self {
        Self {
            rpc: RpcClient::new(rpc_url),
            cache: PriceCache::new(),
            decimals_cache: DecimalsCache::new(),
            config,
        }
    }
}

#[async_trait::async_trait]
impl PriceProvider for LayeredPriceResolver {
    async fn price_at_block(
        &self,
        asset: &AssetId,
        block_number: u64,
    ) -> Result<PriceQuote, PriceError> {
        // Check cache first.
        if let Some(cached) = self.cache.get_quote(asset, block_number).await {
            return Ok(cached);
        }

        let quote = self.resolve(asset, block_number).await?;
        self.cache
            .set_quote(*asset, block_number, quote.clone())
            .await;
        Ok(quote)
    }
}

impl LayeredPriceResolver {
    async fn resolve(&self, asset: &AssetId, block_number: u64) -> Result<PriceQuote, PriceError> {
        // Best-effort: stablecoins/wrapped don't need a real timestamp.
        let block_timestamp = self
            .cache
            .get_or_fetch_timestamp(&self.rpc, block_number)
            .await
            .unwrap_or_else(|e| {
                log::debug!("L7: timestamp fetch failed for block {block_number}: {e}");
                0
            });

        match asset {
            // --- NativeEth: use ETH anchor directly ---
            AssetId::NativeEth => {
                let price = eth_anchor::eth_usd_at_block(&self.rpc, &self.cache, block_number)
                    .await
                    .map_err(|e| {
                        log::warn!("L7: ETH/USD anchor failed at block {block_number}: {e}");
                        e
                    })?;
                Ok(PriceQuote {
                    price_usd: price,
                    confidence: 0.95,
                    source: PriceSource::ChainlinkFeed,
                    method: ValuationMethod::DirectOracle,
                    block_number,
                    block_timestamp,
                    snapshot_hash: build_snapshot_hash(
                        asset,
                        block_number,
                        price,
                        PriceSource::ChainlinkFeed,
                    ),
                    decimals: 18,
                    decimals_assumed: false,
                })
            }

            // --- ERC20 ---
            AssetId::Erc20(token) => {
                self.resolve_erc20(*token, block_number, block_timestamp)
                    .await
            }

            // --- NFTs / ERC1155: unpriced at MVP ---
            AssetId::Nft(..) | AssetId::Erc1155(..) => {
                Ok(unpriced_quote(asset, block_number, block_timestamp))
            }
        }
    }

    async fn resolve_erc20(
        &self,
        token: Address,
        block_number: u64,
        block_timestamp: u64,
    ) -> Result<PriceQuote, PriceError> {
        // Safety check.
        if token_safety::check_token(token) == TokenSafetyVerdict::Blacklisted {
            return Ok(unpriced_quote(
                &AssetId::Erc20(token),
                block_number,
                block_timestamp,
            ));
        }

        // 1. Stablecoin peg.
        if let Some(q) = stablecoin::try_stable_price(token, block_number, block_timestamp) {
            return Ok(q);
        }

        // 2. Wrapped parity.
        if let Some(q) =
            wrapped::try_wrapped_price(&self.rpc, &self.cache, token, block_number, block_timestamp)
                .await
        {
            return Ok(q);
        }

        // 3. Uniswap V3 TWAP.
        match dex_v3::price_v3(
            &self.rpc,
            &self.cache,
            &self.decimals_cache,
            token,
            block_number,
            block_timestamp,
        )
        .await
        {
            Ok(q) => return Ok(q),
            Err(e) => log::debug!("L7: V3 pricing failed for {token}: {e}"),
        }

        // 4. Uniswap V2 reserves.
        match dex_v2::price_v2(
            &self.rpc,
            &self.cache,
            &self.decimals_cache,
            token,
            block_number,
            block_timestamp,
        )
        .await
        {
            Ok(q) => return Ok(q),
            Err(e) => log::debug!("L7: V2 pricing failed for {token}: {e}"),
        }

        // 5. Derived two-hop: if a TOKEN/WETH V3 or V2 pool exists, derive via ETH.
        //    (Already attempted in steps 3/4 since WETH is in QUOTE_TOKENS.)

        // 6. Unpriced.
        Ok(unpriced_quote(
            &AssetId::Erc20(token),
            block_number,
            block_timestamp,
        ))
    }
}

#[async_trait::async_trait]
impl PoolDepthProvider for LayeredPriceResolver {
    async fn pool_depth_usd(
        &self,
        token_a: Address,
        token_b: Address,
        block_number: u64,
    ) -> Option<f64> {
        pool_depth::pool_depth_usd(&self.rpc, &self.cache, token_a, token_b, block_number).await
    }
}

fn unpriced_quote(asset: &AssetId, block_number: u64, block_timestamp: u64) -> PriceQuote {
    PriceQuote {
        price_usd: 0.0,
        confidence: 0.0,
        source: PriceSource::None,
        method: ValuationMethod::Unpriced,
        block_number,
        block_timestamp,
        snapshot_hash: build_snapshot_hash(asset, block_number, 0.0, PriceSource::None),
        decimals: 0,
        decimals_assumed: false,
    }
}
