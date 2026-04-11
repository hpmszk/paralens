//! Strategy-specific PnL classification rules (13 strategies).
//!
//! Each rule determines `strategy_net_after_costs_usd`, optional `atomic_profit_usd`,
//! `unrealized_pnl_usd`, and boolean flags based on the `SemanticStrategy` from L6.

use crate::pnl::types::{AssetPnL, StrategyPnLResult, ValuationMethod};
use crate::semantic::{DebtLifecycle, EconomicMeta, SemanticStrategy};

/// Apply strategy-aware rules to convert raw per-asset USD deltas into
/// strategy net / optional atomic profit with correct open-exposure and debt flags.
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
            return StrategyPnLResult {
                strategy_net_after_costs_usd: 0.0,
                atomic_profit_usd: None,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: has_new_debt(economic_meta),
            };
        }
    };

    match strategy {
        // ---------------------------------------------------------------
        // SpotTrade: wallet delta after gas; not atomic “profit” without basis.
        // ---------------------------------------------------------------
        SemanticStrategy::SpotTrade => {
            let has_priced_assets = per_asset_net
                .iter()
                .any(|a| a.valuation_method != ValuationMethod::Unpriced);
            let net_base = if has_priced_assets {
                net_balance_change_usd
            } else {
                0.0
            };
            let strategy_net = net_base - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: None,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // Arbitrage: execution-space PnL for closed same-asset cycles; else balance net.
        // ---------------------------------------------------------------
        SemanticStrategy::Arbitrage => {
            let base = if is_closed_cycle {
                execution_pnl_usd
            } else {
                net_balance_change_usd
            };
            let strategy_net = base - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: is_closed_cycle.then_some(strategy_net),
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanArbitrage: same closed-cycle rule, then flash fees and gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanArbitrage => {
            let base = if is_closed_cycle {
                execution_pnl_usd
            } else {
                net_balance_change_usd
            };
            let strategy_net = base - flash_loan_fees_usd - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: is_closed_cycle.then_some(strategy_net),
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanLiquidation: net USD balance change (collateral - debt) minus costs.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanLiquidation => {
            let strategy_net =
                net_balance_change_usd - flash_loan_fees_usd - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: Some(strategy_net),
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanLeverage: opens position, all gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanLeverage => StrategyPnLResult {
            strategy_net_after_costs_usd: -gas_cost_usd,
            atomic_profit_usd: None,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: true,
            contains_new_debt: true,
        },

        // ---------------------------------------------------------------
        // Borrow: receiving borrowed funds is NOT profit.
        // ---------------------------------------------------------------
        SemanticStrategy::Borrow => StrategyPnLResult {
            strategy_net_after_costs_usd: -gas_cost_usd,
            atomic_profit_usd: None,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: true,
        },

        // ---------------------------------------------------------------
        // Repay: repayment is NOT loss.
        // ---------------------------------------------------------------
        SemanticStrategy::Repay => StrategyPnLResult {
            strategy_net_after_costs_usd: -gas_cost_usd,
            atomic_profit_usd: None,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // LeverageLoop: entire tx opens exposure.
        // ---------------------------------------------------------------
        SemanticStrategy::LeverageLoop => StrategyPnLResult {
            strategy_net_after_costs_usd: -gas_cost_usd,
            atomic_profit_usd: None,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: true,
            contains_new_debt: has_new_debt(economic_meta),
        },

        // ---------------------------------------------------------------
        // Liquidation: net USD balance change (collateral - debt) minus gas.
        // ---------------------------------------------------------------
        SemanticStrategy::Liquidation => {
            let strategy_net = net_balance_change_usd - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: Some(strategy_net),
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // LiquidityProvision: open exposure (LP token valued via lp_valuation).
        // ---------------------------------------------------------------
        SemanticStrategy::LiquidityProvision => StrategyPnLResult {
            strategy_net_after_costs_usd: -gas_cost_usd,
            atomic_profit_usd: None,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: true,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // LiquidityRemoval: full net wallet delta after gas (not gross receipts).
        // ---------------------------------------------------------------
        SemanticStrategy::LiquidityRemoval => {
            let strategy_net = net_balance_change_usd - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: None,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // Wrap / Unwrap: net USD delta = 0 by definition.
        // ---------------------------------------------------------------
        SemanticStrategy::Wrap | SemanticStrategy::Unwrap => StrategyPnLResult {
            strategy_net_after_costs_usd: -gas_cost_usd,
            atomic_profit_usd: None,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // OneSidedOutflow: net balance change minus gas (same as pure outflow legs).
        // ---------------------------------------------------------------
        SemanticStrategy::OneSidedOutflow => {
            let strategy_net = net_balance_change_usd - gas_cost_usd;
            StrategyPnLResult {
                strategy_net_after_costs_usd: strategy_net,
                atomic_profit_usd: None,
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
        assert!((result.strategy_net_after_costs_usd - 4.0).abs() < 1e-9);
        assert!(result.atomic_profit_usd.is_none());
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
        assert!((result.strategy_net_after_costs_usd + 1.25).abs() < 1e-9);
        assert!(result.atomic_profit_usd.is_none());
    }

    #[test]
    fn liquidity_removal_uses_net_balance_not_gross_received() {
        // +80 USDC in, -50 WETH out (valued) => net +30, not +80 received.
        let per = vec![priced_asset(80.0), priced_asset(-50.0)];
        let nbc = 30.0;
        let result = apply_strategy_rules(
            Some(SemanticStrategy::LiquidityRemoval),
            &dummy_meta(),
            &per,
            nbc,
            0.0,
            false,
            2.0,
            0.0,
        );
        assert!((result.strategy_net_after_costs_usd - 28.0).abs() < 1e-9);
        assert!(result.atomic_profit_usd.is_none());
    }

    #[test]
    fn arbitrage_closed_cycle_sets_atomic_profit() {
        let result = apply_strategy_rules(
            Some(SemanticStrategy::Arbitrage),
            &dummy_meta(),
            &[priced_asset(0.0)],
            0.0,
            12.0,
            true,
            1.0,
            0.0,
        );
        assert!((result.strategy_net_after_costs_usd - 11.0).abs() < 1e-9);
        assert_eq!(result.atomic_profit_usd, Some(result.strategy_net_after_costs_usd));
    }

    #[test]
    fn arbitrage_open_route_has_no_atomic_profit() {
        let result = apply_strategy_rules(
            Some(SemanticStrategy::Arbitrage),
            &dummy_meta(),
            &[priced_asset(1.0), priced_asset(-1.0)],
            0.0,
            99.0,
            false,
            0.5,
            0.0,
        );
        assert!((result.strategy_net_after_costs_usd + 0.5).abs() < 1e-9);
        assert!(result.atomic_profit_usd.is_none());
    }
}
