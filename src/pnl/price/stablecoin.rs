//! Stablecoin peg resolver: canonical-address check, price = 1.0 USD.

use super::constants;
use super::{build_snapshot_hash, PriceQuote};
use crate::pnl::types::{PriceSource, ValuationMethod};
use alloy_primitives::Address;

/// If `token` is a canonical stablecoin, return a `PriceQuote` with price 1.0
/// and confidence 1.0. Otherwise return `None`.
pub fn try_stable_price(
    token: Address,
    block_number: u64,
    block_timestamp: u64,
) -> Option<PriceQuote> {
    if !constants::STABLECOINS.contains(&token) {
        return None;
    }

    let asset = crate::engine::AssetId::Erc20(token);
    let decimals = constants::KNOWN_DECIMALS.get(&token).copied().unwrap_or(18);

    Some(PriceQuote {
        price_usd: 1.0,
        confidence: constants::STABLECOIN_CONFIDENCE,
        source: PriceSource::StablePeg,
        method: ValuationMethod::StableCoinPeg,
        block_number,
        block_timestamp,
        snapshot_hash: build_snapshot_hash(&asset, block_number, 1.0, PriceSource::StablePeg),
        decimals,
        decimals_assumed: false,
    })
}

/// Convenience: is this address a known stablecoin?
pub fn is_stablecoin(token: Address) -> bool {
    constants::STABLECOINS.contains(&token)
}
