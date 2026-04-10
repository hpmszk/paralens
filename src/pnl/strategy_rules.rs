//! Strategy-specific PnL classification rules (13 strategies).
//!
//! Each rule determines `realized_pnl_usd`, `unrealized_pnl_usd`, and boolean flags
//! based on the `SemanticStrategy` from L6.

use crate::pnl::types::{AssetPnL, StrategyPnLResult, ValuationMethod};
use crate::semantic::{DebtLifecycle, EconomicMeta, SemanticStrategy};

/// Apply strategy-aware rules to convert raw per-asset USD deltas into
/// `realized_pnl_usd` / `unrealized_pnl_usd` with correct open-exposure
/// and debt flags.
pub fn apply_strategy_rules(
    strategy: Option<SemanticStrategy>,
    economic_meta: &EconomicMeta,
    per_asset_net: &[AssetPnL],
    net_balance_change_usd: f64,
    execution_pnl_usd: f64,
    is_closed_cycle: bool,
    gas_cost_usd: f64,
    flash_loan_fees_usd: f64,
) -> StrategyPnLResult {
    let strategy = match strategy {
        Some(s) => s,
        None => {
            // No strategy identified — we cannot attribute realized PnL.
            // Preserve accounting separately via `TransactionPnL::net_balance_change_usd`.
            return StrategyPnLResult {
                realized_pnl_usd: 0.0,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: has_new_debt(economic_meta),
            };
        }
    };

    match strategy {
        // ---------------------------------------------------------------
        // SpotTrade: no position close tracking at single-tx level.
        // ---------------------------------------------------------------
        SemanticStrategy::SpotTrade => {
            let has_priced_assets = per_asset_net
                .iter()
                .any(|a| a.valuation_method != ValuationMethod::Unpriced);
            let realized_base = if has_priced_assets {
                net_balance_change_usd
            } else {
                0.0
            };
            StrategyPnLResult {
                realized_pnl_usd: realized_base - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // Arbitrage: for closed same-asset cycles, execution-space PnL is the
        // correct base; otherwise fall back to balance-space accounting.
        // ---------------------------------------------------------------
        SemanticStrategy::Arbitrage => {
            let base = if is_closed_cycle {
                execution_pnl_usd
            } else {
                net_balance_change_usd
            };
            StrategyPnLResult {
                realized_pnl_usd: base - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanArbitrage follows the same closed-cycle rule, then deducts
        // flash fees and gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanArbitrage => {
            let base = if is_closed_cycle {
                execution_pnl_usd
            } else {
                net_balance_change_usd
            };
            StrategyPnLResult {
                realized_pnl_usd: base - flash_loan_fees_usd - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanLiquidation: net USD balance change (collateral - debt)
        // minus flash fees minus gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanLiquidation => StrategyPnLResult {
            realized_pnl_usd: net_balance_change_usd - flash_loan_fees_usd - gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // FlashLoanLeverage: opens position, all gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanLeverage => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: true,
            contains_new_debt: true,
        },

        // ---------------------------------------------------------------
        // Borrow: receiving borrowed funds is NOT profit.
        // ---------------------------------------------------------------
        SemanticStrategy::Borrow => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: true,
        },

        // ---------------------------------------------------------------
        // Repay: repayment is NOT loss.
        // ---------------------------------------------------------------
        SemanticStrategy::Repay => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // LeverageLoop: entire tx opens exposure.
        // ---------------------------------------------------------------
        SemanticStrategy::LeverageLoop => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: true,
            contains_new_debt: has_new_debt(economic_meta),
        },

        // ---------------------------------------------------------------
        // Liquidation: net USD balance change (collateral - debt) minus gas.
        // ---------------------------------------------------------------
        SemanticStrategy::Liquidation => StrategyPnLResult {
            realized_pnl_usd: net_balance_change_usd - gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // LiquidityProvision: open exposure (LP token valued via lp_valuation).
        // ---------------------------------------------------------------
        SemanticStrategy::LiquidityProvision => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: true,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // LiquidityRemoval: received assets minus gas.
        // ---------------------------------------------------------------
        SemanticStrategy::LiquidityRemoval => {
            let received = received_assets_usd(per_asset_net);
            StrategyPnLResult {
                realized_pnl_usd: received - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // Wrap / Unwrap: net USD delta = 0 by definition.
        // ---------------------------------------------------------------
        SemanticStrategy::Wrap | SemanticStrategy::Unwrap => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // OneSidedOutflow: -value_sent - gas.
        // ---------------------------------------------------------------
        SemanticStrategy::OneSidedOutflow => {
            let sent = sent_assets_usd(per_asset_net);
            StrategyPnLResult {
                realized_pnl_usd: -sent - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Sum of positive (received) asset USD values.
fn received_assets_usd(per_asset_net: &[AssetPnL]) -> f64 {
    per_asset_net
        .iter()
        .filter(|a| a.usd_value > 0.0 && a.valuation_method != ValuationMethod::Unpriced)
        .map(|a| a.usd_value)
        .sum()
}

/// Sum of absolute USD values of assets sent out (negative usd_value).
fn sent_assets_usd(per_asset_net: &[AssetPnL]) -> f64 {
    per_asset_net
        .iter()
        .filter(|a| a.usd_value < 0.0 && a.valuation_method != ValuationMethod::Unpriced)
        .map(|a| a.usd_value.abs())
        .sum()
}

fn has_new_debt(meta: &EconomicMeta) -> bool {
    matches!(
        meta.debt_lifecycle,
        DebtLifecycle::Opened | DebtLifecycle::OpenedAndClosed
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::AssetId;
    use crate::pnl::types::PriceSource;
    use alloy_primitives::{Address, I256, U256};

    fn dummy_meta() -> EconomicMeta {
        EconomicMeta {
            capital_source: crate::semantic::CapitalSourceKind::Own,
            debt_lifecycle: DebtLifecycle::None,
            market_interaction: crate::semantic::MarketInteraction::SingleVenue,
            liquidity_interaction: crate::semantic::LiquidityInteraction::None,
        }
    }

    fn priced_asset(value: f64) -> AssetPnL {
        AssetPnL {
            asset: AssetId::Erc20(Address::from([1u8; 20])),
            net_amount: I256::from_raw(U256::from(1u64)),
            decimals: 18,
            price_used: 1.0,
            usd_value: value,
            valuation_method: ValuationMethod::DirectOracle,
            price_source: PriceSource::ChainlinkFeed,
            confidence: 1.0,
        }
    }

    fn unpriced_asset() -> AssetPnL {
        AssetPnL {
            valuation_method: ValuationMethod::Unpriced,
            price_used: 0.0,
            usd_value: 0.0,
            confidence: 0.0,
            ..priced_asset(0.0)
        }
    }

    #[test]
    fn spot_trade_uses_priced_net_balance_change_when_available() {
        let result = apply_strategy_rules(
            Some(SemanticStrategy::SpotTrade),
            &dummy_meta(),
            &[priced_asset(5.0)],
            5.0,
            0.0,
            false,
            1.0,
            0.0,
        );
        assert!((result.realized_pnl_usd - 4.0).abs() < 1e-9);
    }

    #[test]
    fn spot_trade_falls_back_to_gas_only_when_unpriced() {
        let result = apply_strategy_rules(
            Some(SemanticStrategy::SpotTrade),
            &dummy_meta(),
            &[unpriced_asset()],
            9.0,
            0.0,
            false,
            1.25,
            0.0,
        );
        assert!((result.realized_pnl_usd + 1.25).abs() < 1e-9);
    }
}
