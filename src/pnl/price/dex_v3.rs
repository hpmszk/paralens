//! Uniswap V3 TWAP pricing with deterministic pool selection and decimal-safe math.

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

/// Minimum on-chain liquidity (raw `liquidity()` value) to consider a V3 pool.
/// Pools below this are treated as empty.  The USD-denominated filter is applied
/// by the resolver after the price is known.
const MIN_RAW_LIQUIDITY: u128 = 1_000;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Price an ERC20 token via Uniswap V3 TWAP.
///
/// 1. Enumerate candidate pools across quote tokens and fee tiers.
/// 2. Query `liquidity()` for each; select deterministically.
/// 3. Compute 30-block TWAP via `observe()`.
/// 4. Normalize for decimals and token ordering.
pub async fn price_v3(
    rpc: &RpcClient,
    cache: &PriceCache,
    decimals_cache: &DecimalsCache,
    token: Address,
    block_number: u64,
    block_timestamp: u64,
) -> Result<PriceQuote, PriceError> {
    let (pool, quote_token, _fee) = select_pool_pub(rpc, token, block_number).await?;

    let tick = twap_tick(rpc, pool, block_timestamp, block_number).await?;

    let token_decimals_opt = decimals_cache.get(rpc, token, block_number).await.ok();
    let token_decimals = token_decimals_opt.unwrap_or(18);

    let quote_decimals = constants::KNOWN_DECIMALS
        .get(&quote_token)
        .copied()
        .unwrap_or(18);

    // Determine token0/token1 ordering.
    let (token0, _token1) = if token < quote_token {
        (token, quote_token)
    } else {
        (quote_token, token)
    };
    let token_is_token0 = token == token0;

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

    // price(token0 in token1) = 1.0001^tick * 10^(dec0 - dec1)
    let price_ratio = (1.0001_f64).powf(tick as f64);
    let decimal_adjustment = 10_f64.powi(dec0 as i32 - dec1 as i32);
    let price_of_token0_in_token1 = price_ratio * decimal_adjustment;

    // Convert to USD.
    let price_usd = if token_is_token0 {
        // We have price of token in quote_token units.
        let quote_usd = quote_token_usd(rpc, cache, quote_token, block_number).await?;
        price_of_token0_in_token1 * quote_usd
    } else {
        // price_of_token0_in_token1 gives quote/token.
        // price(token in quote) = 1 / price_of_token0_in_token1.
        let quote_usd = quote_token_usd(rpc, cache, quote_token, block_number).await?;
        (1.0 / price_of_token0_in_token1) * quote_usd
    };

    if price_usd <= 0.0 {
        return Err(PriceError::Unpriced);
    }

    let decimals_assumed = token_decimals_opt.is_none();
    let confidence = if decimals_assumed { 0.30 } else { 0.90 };

    let asset = AssetId::Erc20(token);
    Ok(PriceQuote {
        price_usd,
        confidence,
        source: PriceSource::UniswapV3Twap,
        method: ValuationMethod::DexTwap,
        block_number,
        block_timestamp,
        snapshot_hash: build_snapshot_hash(
            &asset,
            block_number,
            price_usd,
            PriceSource::UniswapV3Twap,
        ),
        decimals: token_decimals,
        decimals_assumed,
    })
}

// ---------------------------------------------------------------------------
// Deterministic pool selection
// ---------------------------------------------------------------------------

/// Enumerate V3 pools for `token` across quote tokens and fee tiers.
/// Sort by (quote priority, fee asc, liquidity desc) and pick first with enough liquidity.
pub async fn select_pool_pub(
    rpc: &RpcClient,
    token: Address,
    block_number: u64,
) -> Result<(Address, Address, u32), PriceError> {
    struct Candidate {
        pool: Address,
        quote: Address,
        fee: u32,
        quote_priority: u8,
        liquidity: u128,
    }

    let mut candidates: Vec<Candidate> = Vec::new();

    for (qi, &quote) in constants::QUOTE_TOKENS.iter().enumerate() {
        if quote == token {
            continue;
        }
        for &fee in &constants::V3_FEE_TIERS {
            let pool = pool_address::v3_pool_address(token, quote, fee);
            match query_liquidity_pub(rpc, pool, block_number).await {
                Ok(liq) if liq >= MIN_RAW_LIQUIDITY => {
                    candidates.push(Candidate {
                        pool,
                        quote,
                        fee,
                        quote_priority: qi as u8,
                        liquidity: liq,
                    });
                }
                _ => {}
            }
        }
    }

    if candidates.is_empty() {
        return Err(PriceError::NoPool);
    }

    // Deterministic sort: quote priority asc, fee asc, liquidity desc.
    candidates.sort_by(|a, b| {
        a.quote_priority
            .cmp(&b.quote_priority)
            .then(a.fee.cmp(&b.fee))
            .then(b.liquidity.cmp(&a.liquidity))
    });

    let best = &candidates[0];
    Ok((best.pool, best.quote, best.fee))
}

/// Call `liquidity()` on a V3 pool. Returns 0 if the pool doesn't exist.
pub async fn query_liquidity_pub(
    rpc: &RpcClient,
    pool: Address,
    block_number: u64,
) -> Result<u128, PriceError> {
    let data = constants::SEL_LIQUIDITY.to_vec();
    let result = rpc.eth_call(pool, &data, block_number).await?;
    if result.len() < 32 {
        return Ok(0);
    }
    // liquidity() returns uint128 encoded as 32-byte word.
    let val = U256::from_be_slice(&result[0..32]);
    Ok(val.to::<u128>())
}

// ---------------------------------------------------------------------------
// TWAP via observe()
// ---------------------------------------------------------------------------

/// Compute the average tick over a ~30-block window using `observe()`.
///
/// `observe([seconds_ago, 0])` returns two `tickCumulative` values; the average
/// tick = `(cum[1] - cum[0]) / seconds_elapsed`.
pub async fn twap_tick(
    rpc: &RpcClient,
    pool: Address,
    _block_timestamp: u64,
    block_number: u64,
) -> Result<i32, PriceError> {
    // 30 blocks * ~12 sec = 360 seconds.
    let seconds_ago: u32 = 360;

    // ABI: observe(uint32[])
    // offset(32) + length(32) + element(32)... two elements.
    let mut calldata = Vec::with_capacity(4 + 32 + 32 + 64);
    calldata.extend_from_slice(&constants::SEL_OBSERVE);
    // offset to dynamic array = 0x20
    calldata.extend_from_slice(&[0u8; 31]);
    calldata.push(0x20);
    // array length = 2
    calldata.extend_from_slice(&[0u8; 31]);
    calldata.push(0x02);
    // element 0 = seconds_ago
    let mut el0 = [0u8; 32];
    el0[28..32].copy_from_slice(&seconds_ago.to_be_bytes());
    calldata.extend_from_slice(&el0);
    // element 1 = 0
    calldata.extend_from_slice(&[0u8; 32]);

    let result = rpc.eth_call(pool, &calldata, block_number).await?;

    // Returns: (int56[] tickCumulatives, uint160[] secondsPerLiquidityCumulativeX128s)
    // Dynamic array layout:
    //   offset_ticks(32) + offset_spl(32)
    //   ticks: length(32) + data...
    //   spl: length(32) + data...
    if result.len() < 192 {
        return Err(PriceError::Rpc("observe() response too short".into()));
    }

    // Parse tick cumulatives: two int56 values encoded as int256 at known offsets.
    // offset_ticks is at result[0..32], value should be 0x40 (64).
    let ticks_offset = U256::from_be_slice(&result[0..32]).to::<usize>();
    let _ticks_len = U256::from_be_slice(&result[ticks_offset..ticks_offset + 32]).to::<usize>();
    let tick_cum_0 = i256_to_i64(&result[ticks_offset + 32..ticks_offset + 64]);
    let tick_cum_1 = i256_to_i64(&result[ticks_offset + 64..ticks_offset + 96]);

    let delta = tick_cum_1 - tick_cum_0;
    let avg_tick = (delta / seconds_ago as i64) as i32;
    Ok(avg_tick)
}

fn i256_to_i64(bytes: &[u8]) -> i64 {
    let i = alloy_primitives::I256::from_be_bytes(bytes[..32].try_into().unwrap_or([0u8; 32]));
    i.as_i64()
}

// ---------------------------------------------------------------------------
// Quote token USD conversion
// ---------------------------------------------------------------------------

/// Convert quote token amount to USD.
async fn quote_token_usd(
    rpc: &RpcClient,
    cache: &PriceCache,
    quote_token: Address,
    block_number: u64,
) -> Result<f64, PriceError> {
    if stablecoin::is_stablecoin(quote_token) {
        return Ok(1.0);
    }
    if quote_token == constants::WETH {
        return eth_anchor::eth_usd_at_block(rpc, cache, block_number).await;
    }
    Err(PriceError::Other(format!(
        "unknown quote token {:?}",
        quote_token
    )))
}
