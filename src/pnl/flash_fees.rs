//! Flash loan fee extraction from L6 `FundingStrategy`.

use crate::pnl::price::{PriceProvider, PriceError};
use crate::semantic::{EconomicNarrative, FundingStrategy};

use alloy_primitives::U256;

/// Extract flash loan fee in USD from the L6 economic narrative.
///
/// The fee is `repaid - borrowed` in the flash loan asset, already computed
/// deterministically by L6. We price that delta to get USD.
pub async fn flash_loan_fees_usd(
    narrative: &EconomicNarrative,
    price_provider: &dyn PriceProvider,
    block_number: u64,
) -> Result<f64, PriceError> {
    match &narrative.strategy.funding_strategy {
        FundingStrategy::FlashLoan { asset, fee, .. } => {
            if *fee == U256::ZERO {
                return Ok(0.0);
            }
            let quote = price_provider.price_at_block(asset, block_number).await?;
            let fee_f64 = u256_to_f64_decimals(*fee, quote.decimals);
            Ok(fee_f64 * quote.price_usd)
        }
        _ => Ok(0.0),
    }
}

fn u256_to_f64_decimals(v: U256, decimals: u8) -> f64 {
    let bytes = v.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap());
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap());
    let raw = (hi as f64) * 2.0_f64.powi(128) + (lo as f64);
    raw / 10_f64.powi(decimals as i32)
}
