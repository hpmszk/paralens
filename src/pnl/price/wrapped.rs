//! Wrapped-asset parity resolver: WETH -> ETH price, stETH -> ETH price.

use super::cache::PriceCache;
use super::constants;
use crate::engine::WrappedMapping;
use super::eth_anchor;
use super::rpc::RpcClient;
use super::{build_snapshot_hash, PriceQuote};
use crate::engine::AssetId;
use crate::pnl::types::{PriceSource, ValuationMethod};
use alloy_primitives::Address;

/// If `token` has a wrapped-parity mapping, return its USD price
/// by delegating to the underlying asset (ETH anchor for WETH/stETH).
pub async fn try_wrapped_price(
    rpc: &RpcClient,
    cache: &PriceCache,
    token: Address,
    block_number: u64,
    block_timestamp: u64,
) -> Option<PriceQuote> {
    let mapping = constants::WRAPPED_PARITY.get(&token)?;

    let price_usd = match mapping {
        WrappedMapping::NativeEth => eth_anchor::eth_usd_at_block(rpc, cache, block_number)
            .await
            .ok()?,
    };

    let asset = AssetId::Erc20(token);
    let decimals = constants::KNOWN_DECIMALS.get(&token).copied().unwrap_or(18);

    Some(PriceQuote {
        price_usd,
        confidence: 0.95,
        source: PriceSource::WrappedParity,
        method: ValuationMethod::WrappedParity,
        block_number,
        block_timestamp,
        snapshot_hash: build_snapshot_hash(
            &asset,
            block_number,
            price_usd,
            PriceSource::WrappedParity,
        ),
        decimals,
        decimals_assumed: false,
    })
}
