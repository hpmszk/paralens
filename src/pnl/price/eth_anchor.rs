//! ETH/USD anchor: Chainlink `latestRoundData()` primary, USDC/WETH V3 TWAP fallback.

use super::cache::PriceCache;
use super::constants;
use super::dex_v3;
use super::pool_address;
use super::rpc::RpcClient;
use super::PriceError;

/// Resolve ETH/USD at `block_number`. Result is cached per-block.
///
/// 1. Chainlink ETH/USD feed via `latestRoundData()`.
/// 2. Fallback: USDC/WETH Uniswap V3 500-fee pool TWAP.
pub async fn eth_usd_at_block(
    rpc: &RpcClient,
    cache: &PriceCache,
    block_number: u64,
) -> Result<f64, PriceError> {
    if let Some(cached) = cache.get_eth_usd(block_number).await {
        return Ok(cached);
    }

    match chainlink_eth_usd(rpc, block_number).await {
        Ok(price) if price > 0.0 => {
            cache.set_eth_usd(block_number, price).await;
            return Ok(price);
        }
        Err(e) => log::debug!("L7: Chainlink ETH/USD failed at block {block_number}: {e}"),
        _ => log::debug!("L7: Chainlink returned non-positive price at block {block_number}"),
    }

    let price = usdc_weth_v3_fallback(rpc, cache, block_number).await?;
    cache.set_eth_usd(block_number, price).await;
    Ok(price)
}

/// Query Chainlink ETH/USD aggregator: `latestRoundData()` at block.
/// Returns answer / 1e8 (Chainlink uses 8-decimal precision).
async fn chainlink_eth_usd(rpc: &RpcClient, block_number: u64) -> Result<f64, PriceError> {
    let data = constants::SEL_LATEST_ROUND_DATA.to_vec();
    let result = rpc
        .eth_call(constants::CHAINLINK_ETH_USD, &data, block_number)
        .await?;

    // latestRoundData() returns (uint80 roundId, int256 answer, uint256 startedAt,
    //                            uint256 updatedAt, uint80 answeredInRound)
    // Each field is 32 bytes. answer is at offset 32..64.
    if result.len() < 160 {
        return Err(PriceError::NoEthAnchor(
            "Chainlink response too short".into(),
        ));
    }

    let answer_bytes: [u8; 32] = result[32..64]
        .try_into()
        .map_err(|_| PriceError::NoEthAnchor("bad answer slice".into()))?;
    let answer = alloy_primitives::I256::from_be_bytes(answer_bytes);

    if answer.is_negative() || answer.is_zero() {
        return Err(PriceError::NoEthAnchor("non-positive answer".into()));
    }

    // answer is in 8-decimal fixed point.
    let raw = answer.as_i64() as f64;
    Ok(raw / 1e8)
}

/// Fallback: derive ETH price from USDC/WETH Uniswap V3 500-fee pool TWAP.
/// USDC has 6 decimals, WETH has 18 decimals.
async fn usdc_weth_v3_fallback(
    rpc: &RpcClient,
    cache: &PriceCache,
    block_number: u64,
) -> Result<f64, PriceError> {
    let pool = pool_address::v3_pool_address(constants::USDC, constants::WETH, 500);

    let block_timestamp = cache.get_or_fetch_timestamp(rpc, block_number).await?;

    let tick = dex_v3::twap_tick(rpc, pool, block_timestamp, block_number).await?;

    // In this pool token0 = USDC (lower address), token1 = WETH.
    // tick price = 1.0001^tick gives token1/token0 = WETH/USDC.
    // We want ETH/USD = 1 / (WETH/USDC ratio) ... actually:
    // sqrtPrice encodes price of token0 in terms of token1.
    // tick > 0 means token0 is expensive in terms of token1.
    // price(token0 in token1) = 1.0001^tick
    // USDC is token0, WETH is token1.
    // price(USDC in WETH) = 1.0001^tick
    // price(ETH in USD) = 1 / (1.0001^tick) * 10^(18-6) ... need decimal adjustment.
    //
    // Standard formula: price = 1.0001^tick * 10^(decimals0 - decimals1)
    // This gives price of token0 in terms of token1.
    // USDC_per_WETH = 1 / (1.0001^tick * 10^(6-18))
    //               = 10^12 / 1.0001^tick
    // ETH_USD = USDC_per_WETH (since USDC ≈ $1)

    let price_ratio = (1.0001_f64).powf(tick as f64);
    // price of token0 (USDC) in token1 (WETH) = price_ratio * 10^(dec0-dec1)
    // = price_ratio * 10^(6-18) = price_ratio * 1e-12
    // ETH_USD = 1 / (price_ratio * 1e-12) = 1e12 / price_ratio
    let eth_usd = 1e12 / price_ratio;

    if eth_usd <= 0.0 || eth_usd > 1_000_000.0 {
        return Err(PriceError::NoEthAnchor(
            "V3 fallback price out of range".into(),
        ));
    }

    Ok(eth_usd)
}
