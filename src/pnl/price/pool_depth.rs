//! Pool depth estimation for liquidity utilization ratio.
//!
//! V2: reserves in quote token, converted to USD.
//! V3: liquidity() * sqrt(price) approximation for depth in USD.

use alloy_primitives::{Address, U256};

use super::cache::PriceCache;
use super::constants;
use super::dex_v2;
use super::dex_v3;
use super::eth_anchor;
use super::pool_address;
use super::rpc::RpcClient;
use super::stablecoin;

/// Estimate pool liquidity in USD for a token pair at block_number.
///
/// Tries V3 first (deterministic pool selection), then V2.
/// Returns None if no pool found or depth cannot be estimated.
pub async fn pool_depth_usd(
    rpc: &RpcClient,
    cache: &PriceCache,
    token_a: Address,
    token_b: Address,
    block_number: u64,
) -> Option<f64> {
    if let Some(d) = pool_depth_v3(rpc, cache, token_a, token_b, block_number).await {
        return Some(d);
    }
    pool_depth_v2(rpc, cache, token_a, token_b, block_number).await
}

/// V2 pool depth: sum of both reserve sides in USD.
async fn pool_depth_v2(
    rpc: &RpcClient,
    cache: &PriceCache,
    token_a: Address,
    token_b: Address,
    block_number: u64,
) -> Option<f64> {
    for &quote in &constants::QUOTE_TOKENS {
        if quote != token_a && quote != token_b {
            continue;
        }
        let other = if quote == token_a { token_b } else { token_a };
        let pair = pool_address::v2_pair_address(other, quote);
        let reserves = dex_v2::get_reserves_pub(rpc, pair, block_number)
            .await
            .ok()?;
        if reserves.0.is_zero() && reserves.1.is_zero() {
            continue;
        }

        let quote_decimals = constants::KNOWN_DECIMALS.get(&quote).copied().unwrap_or(18);
        let other_decimals = constants::KNOWN_DECIMALS.get(&other).copied().unwrap_or(18);

        let (token0, _token1) = if other < quote {
            (other, quote)
        } else {
            (quote, other)
        };
        let (reserve0, reserve1) = if other == token0 {
            (reserves.0, reserves.1)
        } else {
            (reserves.1, reserves.0)
        };

        let quote_usd = quote_to_usd(rpc, cache, quote, block_number).await.ok()?;
        let reserve_quote_human = u256_to_f64(reserve1) / 10_f64.powi(quote_decimals as i32);
        let depth_quote_side = reserve_quote_human * quote_usd;

        let other_usd = if other == constants::WETH {
            eth_anchor::eth_usd_at_block(rpc, cache, block_number)
                .await
                .ok()?
        } else if stablecoin::is_stablecoin(other) {
            1.0
        } else {
            continue;
        };
        let reserve_other_human = u256_to_f64(reserve0) / 10_f64.powi(other_decimals as i32);
        let depth_other_side = reserve_other_human * other_usd;

        let depth = depth_quote_side + depth_other_side;
        if depth > 1e-6 {
            return Some(depth);
        }
    }
    None
}

async fn quote_to_usd(
    rpc: &RpcClient,
    cache: &PriceCache,
    quote: Address,
    block_number: u64,
) -> Result<f64, super::PriceError> {
    if stablecoin::is_stablecoin(quote) {
        return Ok(1.0);
    }
    if quote == constants::WETH {
        return eth_anchor::eth_usd_at_block(rpc, cache, block_number).await;
    }
    Err(super::PriceError::Other("unknown quote".into()))
}

fn u256_to_f64(v: U256) -> f64 {
    let bytes = v.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    (hi as f64) * (2.0_f64.powi(128)) + (lo as f64)
}

/// V3 pool depth: liquidity * sqrt(price) approximation.
/// Uses the same pool selection as pricing (token vs quote) when one asset is a quote token.
async fn pool_depth_v3(
    rpc: &RpcClient,
    cache: &PriceCache,
    token_a: Address,
    token_b: Address,
    block_number: u64,
) -> Option<f64> {
    let block_ts = cache.get_or_fetch_timestamp(rpc, block_number).await.ok()?;

    let (token, quote_token) = if constants::QUOTE_TOKENS.iter().any(|&q| q == token_a) {
        (token_b, token_a)
    } else if constants::QUOTE_TOKENS.iter().any(|&q| q == token_b) {
        (token_a, token_b)
    } else {
        return None;
    };

    let (pool, _quote, _fee) = dex_v3::select_pool_pub(rpc, token, block_number)
        .await
        .ok()?;
    let tick = dex_v3::twap_tick(rpc, pool, block_ts, block_number)
        .await
        .ok()?;
    let liquidity = dex_v3::query_liquidity_pub(rpc, pool, block_number)
        .await
        .ok()?;
    if liquidity < 1000 {
        return None;
    }

    let quote_decimals = constants::KNOWN_DECIMALS
        .get(&quote_token)
        .copied()
        .unwrap_or(18);
    let token_decimals = constants::KNOWN_DECIMALS.get(&token).copied().unwrap_or(18);

    let (token0, _token1) = if token < quote_token {
        (token, quote_token)
    } else {
        (quote_token, token)
    };
    let token_is_token0 = token == token0;

    let price_ratio = (1.0001_f64).powf(tick as f64);
    let dec0 = if token_is_token0 {
        token_decimals
    } else {
        quote_decimals
    };
    let dec1 = if token_is_token0 {
        quote_decimals
    } else {
        token_decimals
    };
    let price_token0_in_token1 = price_ratio * 10_f64.powi(dec0 as i32 - dec1 as i32);

    let quote_usd = quote_to_usd(rpc, cache, quote_token, block_number)
        .await
        .ok()?;

    let liquidity_f64 = liquidity as f64;
    let sqrt_price = price_token0_in_token1.sqrt();
    let depth_approx = if token_is_token0 {
        liquidity_f64 * sqrt_price * quote_usd / 10_f64.powi(quote_decimals as i32)
    } else {
        liquidity_f64 / sqrt_price * quote_usd / 10_f64.powi(quote_decimals as i32)
    };

    if depth_approx > 1e-6 {
        Some(depth_approx)
    } else {
        None
    }
}
