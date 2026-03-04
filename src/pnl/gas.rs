//! Gas cost USD calculation from `GasAccounting` + ETH anchor price.

use alloy_primitives::U256;

use crate::engine::GasAccounting;
use crate::pnl::price::cache::PriceCache;
use crate::pnl::price::eth_anchor;
use crate::pnl::price::rpc::RpcClient;
use crate::pnl::price::PriceError;

/// Compute gas cost in USD.
///
/// `gas_eth = GasAccounting::total_cost()` (wei, U256)
/// `gas_usd = gas_eth_f64 * eth_usd`
pub async fn gas_cost_usd(
    gas: &GasAccounting,
    rpc: &RpcClient,
    cache: &PriceCache,
    block_number: u64,
) -> Result<f64, PriceError> {
    let gas_wei = gas.total_cost();
    if gas_wei == U256::ZERO {
        return Ok(0.0);
    }
    let eth_price = eth_anchor::eth_usd_at_block(rpc, cache, block_number).await?;
    let gas_eth = u256_to_f64_18dec(gas_wei);
    Ok(gas_eth * eth_price)
}

/// Convert a U256 wei value (18-decimal) to f64.
pub fn u256_to_f64_18dec(v: U256) -> f64 {
    let bytes = v.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    let raw = (hi as f64) * 2.0_f64.powi(128) + (lo as f64);
    raw / 1e18
}
