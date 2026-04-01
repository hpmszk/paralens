//! Uniswap V2 reserve-based pricing (fallback for tokens without V3 pools).

use alloy_primitives::{Address, U256};

use super::cache::PriceCache;
use super::constants;
use super::decimals::DecimalsCache;
use super::eth_anchor;
use super::pool_address;
use super::rpc::RpcClient;
use super::stablecoin;
use super::{build_snapshot_hash, PriceError, PriceQuote};
use crate::engine::AssetId;
use crate::pnl::types::{PriceSource, ValuationMethod};

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Price an ERC20 token via Uniswap V2 reserves at `block_number`.
///
/// Tries each quote token in priority order (USDC, USDT, WETH).
/// Uses `getReserves()` to derive `price = reserve_quote / reserve_token`
/// (with decimal normalisation).
pub async fn price_v2(
    rpc: &RpcClient,
    cache: &PriceCache,
    decimals_cache: &DecimalsCache,
    token: Address,
    block_number: u64,
    block_timestamp: u64,
) -> Result<PriceQuote, PriceError> {
    // Defer decimals fetch: find a pool first, then fetch decimals.
    // This prevents a failing decimals() from killing all pool lookups.
    let token_decimals = decimals_cache.get(rpc, token, block_number).await.ok();

    for &quote in &constants::QUOTE_TOKENS {
        if quote == token {
            continue;
        }
        let pair = pool_address::v2_pair_address(token, quote);
        let reserves = match get_reserves_pub(rpc, pair, block_number).await {
            Ok(r) => r,
            Err(_) => continue,
        };
        if reserves.0.is_zero() || reserves.1.is_zero() {
            continue;
        }

        // If decimals() wasn't available, default to 18 (most common).
        let td = token_decimals.unwrap_or(18);

        let (token0, _token1) = if token < quote {
            (token, quote)
        } else {
            (quote, token)
        };
        let token_is_token0 = token == token0;

        let quote_decimals = constants::KNOWN_DECIMALS.get(&quote).copied().unwrap_or(18);

        let (reserve_token, reserve_quote) = if token_is_token0 {
            (reserves.0, reserves.1)
        } else {
            (reserves.1, reserves.0)
        };

        // price(token) in quote units = reserve_quote / reserve_token
        // adjusted for decimals: price = (reserve_quote / 10^qd) / (reserve_token / 10^td)
        //                              = (reserve_quote * 10^td) / (reserve_token * 10^qd)
        let numerator = u256_to_f64(reserve_quote) * 10_f64.powi(td as i32);
        let denominator = u256_to_f64(reserve_token) * 10_f64.powi(quote_decimals as i32);
        if denominator == 0.0 {
            continue;
        }
        let price_in_quote = numerator / denominator;

        let quote_usd = quote_to_usd(rpc, cache, quote, block_number).await?;
        let price_usd = price_in_quote * quote_usd;

        if price_usd <= 0.0 {
            continue;
        }

        let decimals_assumed = token_decimals.is_none();
        // Lower confidence significantly when decimals are assumed.
        let confidence = if decimals_assumed { 0.30 } else { 0.70 };

        let asset = AssetId::Erc20(token);
        return Ok(PriceQuote {
            price_usd,
            confidence,
            source: PriceSource::UniswapV2Reserves,
            method: ValuationMethod::DexTwap,
            block_number,
            block_timestamp,
            snapshot_hash: build_snapshot_hash(
                &asset,
                block_number,
                price_usd,
                PriceSource::UniswapV2Reserves,
            ),
            decimals: td,
            decimals_assumed,
        });
    }

    Err(PriceError::NoPool)
}

// ---------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------

/// Call `getReserves()` on a V2 pair.
/// Returns `(reserve0, reserve1)`.
pub async fn get_reserves_pub(
    rpc: &RpcClient,
    pair: Address,
    block_number: u64,
) -> Result<(U256, U256), PriceError> {
    let data = constants::SEL_GET_RESERVES.to_vec();
    let result = rpc.eth_call(pair, &data, block_number).await?;

    // getReserves() returns (uint112 reserve0, uint112 reserve1, uint32 blockTimestampLast)
    // encoded as three 32-byte words.
    if result.len() < 96 {
        return Err(PriceError::NoPool);
    }

    let r0 = U256::from_be_slice(&result[0..32]);
    let r1 = U256::from_be_slice(&result[32..64]);
    Ok((r0, r1))
}

async fn quote_to_usd(
    rpc: &RpcClient,
    cache: &PriceCache,
    quote: Address,
    block_number: u64,
) -> Result<f64, PriceError> {
    if stablecoin::is_stablecoin(quote) {
        return Ok(1.0);
    }
    if quote == constants::WETH {
        return eth_anchor::eth_usd_at_block(rpc, cache, block_number).await;
    }
    Err(PriceError::Other(format!(
        "unknown quote token {:?}",
        quote
    )))
}

fn u256_to_f64(v: U256) -> f64 {
    // For reserve values (up to ~112 bits) this is lossless enough.
    let bytes = v.to_be_bytes::<32>();
    // Convert to u128 from the lower 16 bytes (safe for 112-bit reserves).
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    (hi as f64) * (2.0_f64.powi(128)) + (lo as f64)
}
