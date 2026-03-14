//! LP token valuation: detect LP mint/burn and value via sum-of-deposits method.

use alloy_primitives::{Address, I256};
use std::collections::HashMap;

use crate::engine::{AssetId, Primitive, PrimitiveKind};
use crate::pnl::price::constants;
use crate::pnl::types::{AssetPnL, PriceSource, ValuationMethod};
use crate::semantic::SemanticStrategy;

/// For `LiquidityProvision` transactions, identify the LP token minted and
/// value it as the sum of deposited (outflowing) asset USD values.
///
/// Returns `Some(AssetPnL)` for the LP token if one was detected, along with
/// the confidence of the valuation.
pub async fn value_lp_mint(
    strategy: Option<SemanticStrategy>,
    _initiator: Address,
    initiator_net_delta: &HashMap<AssetId, I256>,
    priced_assets: &[AssetPnL],
    primitives: &[Primitive],
    _block_number: u64,
    _block_timestamp: u64,
) -> Option<AssetPnL> {
    if strategy != Some(SemanticStrategy::LiquidityProvision) {
        return None;
    }

    // Find the minted asset: look for a Mint primitive and cross-reference with
    // positive initiator net delta (LP tokens received).
    let minted_assets: Vec<AssetId> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();

    // The LP token is the minted asset that the initiator received (positive delta).
    let lp_asset = minted_assets.iter().find(|a| {
        initiator_net_delta
            .get(a)
            .map_or(false, |d| d.is_positive())
    })?;

    // Already priced by the resolver? If so, skip (resolver would have returned Unpriced).
    if priced_assets
        .iter()
        .any(|ap| ap.asset == *lp_asset && ap.valuation_method != ValuationMethod::Unpriced)
    {
        return None;
    }

    // Sum of deposited assets: the absolute USD value of every asset the initiator
    // sent out (negative delta), excluding gas (NativeEth small amounts).
    let mut deposited_usd = 0.0_f64;
    let mut min_confidence = 1.0_f64;
    let mut any_deposit = false;

    for ap in priced_assets {
        // Skip the LP token itself and unpriced assets.
        if ap.asset == *lp_asset {
            continue;
        }
        if ap.valuation_method == ValuationMethod::Unpriced {
            continue;
        }

        // Negative initiator net delta = asset sent out = deposited into pool.
        let net = initiator_net_delta
            .get(&ap.asset)
            .copied()
            .unwrap_or(I256::ZERO);
        if net.is_negative() {
            deposited_usd += ap.usd_value.abs();
            min_confidence = min_confidence.min(ap.confidence);
            any_deposit = true;
        }
    }

    if !any_deposit || deposited_usd == 0.0 {
        return None;
    }

    let lp_net = initiator_net_delta
        .get(lp_asset)
        .copied()
        .unwrap_or(I256::ZERO);
    let confidence = min_confidence * 0.80;
    let decimals = match lp_asset {
        AssetId::Erc20(addr) => constants::KNOWN_DECIMALS
            .get(addr)
            .copied()
            .unwrap_or(18),
        _ => 18,
    };

    Some(AssetPnL {
        asset: *lp_asset,
        net_amount: lp_net,
        decimals,
        price_used: deposited_usd, // Total USD value of all LP tokens received.
        usd_value: deposited_usd,
        valuation_method: ValuationMethod::HistoricalCostBasisAtDeposit,
        price_source: PriceSource::LpDecomposition,
        confidence,
    })
}

/// For `LiquidityRemoval`, the burned LP token should NOT be priced.
/// Instead, the received assets are priced directly.
/// This function returns `true` if the asset looks like a burned LP token
/// in a removal context.
pub fn is_lp_burn(
    strategy: Option<SemanticStrategy>,
    asset: &AssetId,
    initiator_net_delta: &HashMap<AssetId, I256>,
    primitives: &[Primitive],
) -> bool {
    if strategy != Some(SemanticStrategy::LiquidityRemoval) {
        return false;
    }

    let burned_assets: Vec<AssetId> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();

    // Burned LP token = appears in Burn primitives and initiator has negative delta.
    burned_assets.contains(asset)
        && initiator_net_delta
            .get(asset)
            .map_or(false, |d| d.is_negative())
}
