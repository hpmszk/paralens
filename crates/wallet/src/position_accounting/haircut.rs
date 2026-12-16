//! Sellability haircut — suppress phantom value from illiquid/manipulable marks.
//!
//! A token can show an enormous mark from a thin or manipulated pool while being
//! effectively unsellable. Left unhaircut, that phantom value dominates portfolio
//! marks and makes any "smart money" ranking built on top garbage. The haircut
//! discounts a holding's *market value* (never its cost basis, and never a
//! realized trade — a realized fill is truth) by a factor derived from the price's
//! trust tier and pool liquidity.
//!
//! The model is a deliberately conservative, monotonic heuristic in basis points
//! (0–10_000). It is applied only when *valuing open holdings*; anything the
//! engine can price with High confidence (Chainlink, stable peg) is untouched.

use alloy_primitives::I256;

use paralens_txn::l6_economic::policy::{FixedPointAmount, PinnedPrice, PriceConfidence};

/// Full value, no discount.
const FULL_BPS: u32 = 10_000;

/// Sellability factor in basis points for a mark of the given trust tier and pool
/// liquidity. Higher = more sellable = less haircut. Monotonic in liquidity within
/// a tier, and monotonic in confidence.
#[must_use]
pub fn sellability_bps(confidence: PriceConfidence, liquidity_usd: Option<u64>) -> u32 {
    match confidence {
        // Authoritative anchor (Chainlink / registry stable peg): trust the mark.
        PriceConfidence::High => FULL_BPS,
        // Deep-pool TWAP: near-full, tapering as the pool thins.
        PriceConfidence::Medium => match liquidity_usd {
            Some(l) if l >= 1_000_000 => FULL_BPS,
            Some(l) if l >= 100_000 => 9_000,
            _ => 7_500,
        },
        // Thin-pool / spot-reserve pricing that is plausibly manipulable: discount
        // hard, and harder still the thinner the pool.
        PriceConfidence::Low => match liquidity_usd {
            Some(l) if l >= 1_000_000 => 8_000,
            Some(l) if l >= 100_000 => 5_000,
            Some(l) if l >= 10_000 => 2_000,
            _ => 500,
        },
    }
}

/// The haircut for a specific pinned price.
#[must_use]
pub fn price_haircut_bps(price: &PinnedPrice) -> u32 {
    sellability_bps(price.confidence, price.liquidity_usd)
}

/// Scale a fixed-point value by `bps`/10_000, preserving scale and sign. Used to
/// apply a sellability factor to a market value. Saturates rather than panicking
/// on the (astronomically unlikely) multiplication overflow.
#[must_use]
pub fn apply_bps(value: &FixedPointAmount, bps: u32) -> FixedPointAmount {
    if bps == FULL_BPS {
        return value.clone();
    }
    let bps_i = I256::try_from(bps).unwrap_or(I256::ZERO);
    let denom = I256::try_from(FULL_BPS).unwrap_or(I256::ONE);
    let scaled = value
        .value
        .checked_mul(bps_i)
        .map(|product| product / denom)
        .unwrap_or(value.value);
    FixedPointAmount {
        value: scaled,
        scale: value.scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(v: i64, scale: u32) -> FixedPointAmount {
        FixedPointAmount {
            value: I256::try_from(v).unwrap(),
            scale,
        }
    }

    #[test]
    fn high_confidence_is_never_haircut() {
        assert_eq!(sellability_bps(PriceConfidence::High, None), FULL_BPS);
        assert_eq!(
            sellability_bps(PriceConfidence::High, Some(1)),
            FULL_BPS,
            "an authoritative anchor is trusted regardless of pool depth"
        );
    }

    #[test]
    fn low_confidence_thin_pool_is_hit_hard() {
        // A near-dust pool: barely sellable.
        assert_eq!(sellability_bps(PriceConfidence::Low, Some(1_000)), 500);
        assert_eq!(sellability_bps(PriceConfidence::Low, None), 500);
        // Deeper low-confidence pools recover, but never to full.
        assert_eq!(
            sellability_bps(PriceConfidence::Low, Some(1_000_000)),
            8_000
        );
    }

    #[test]
    fn haircut_is_monotonic_in_liquidity() {
        let thin = sellability_bps(PriceConfidence::Low, Some(5_000));
        let mid = sellability_bps(PriceConfidence::Low, Some(200_000));
        let deep = sellability_bps(PriceConfidence::Low, Some(2_000_000));
        assert!(thin < mid && mid < deep, "more liquidity → less haircut");
    }

    #[test]
    fn confidence_dominates_at_equal_liquidity() {
        let liq = Some(200_000);
        assert!(
            sellability_bps(PriceConfidence::Low, liq)
                < sellability_bps(PriceConfidence::Medium, liq)
        );
    }

    #[test]
    fn apply_bps_scales_and_preserves_sign() {
        assert_eq!(
            apply_bps(&amount(1000, 8), 10_000).value,
            amount(1000, 8).value
        );
        assert_eq!(
            apply_bps(&amount(1000, 8), 5_000).value,
            amount(500, 8).value
        );
        assert_eq!(apply_bps(&amount(1000, 8), 0).value, amount(0, 8).value);
        // Negative marks (a losing holding) haircut toward zero too.
        assert_eq!(
            apply_bps(&amount(-1000, 8), 2_000).value,
            amount(-200, 8).value
        );
    }

    #[test]
    fn apply_bps_preserves_scale() {
        assert_eq!(apply_bps(&amount(1000, 8), 5_000).scale, 8);
    }
}
