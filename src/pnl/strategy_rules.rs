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
    gas_cost_usd: f64,
    flash_loan_fees_usd: f64,
) -> StrategyPnLResult {
    let strategy = match strategy {
        Some(s) => s,
        None => {
            // No strategy identified — fall back to pure accounting minus gas.
            return StrategyPnLResult {
                realized_pnl_usd: net_balance_change_usd - gas_cost_usd,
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
        SemanticStrategy::SpotTrade => StrategyPnLResult {
            realized_pnl_usd: -gas_cost_usd,
            unrealized_pnl_usd: 0.0,
            contains_open_exposure: false,
            contains_new_debt: false,
        },

        // ---------------------------------------------------------------
        // Arbitrage: initiator net positive minus gas.
        // ---------------------------------------------------------------
        SemanticStrategy::Arbitrage => {
            let net_positive = net_positive_usd(per_asset_net);
            StrategyPnLResult {
                realized_pnl_usd: net_positive - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanArbitrage: net delta minus flash fees minus gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanArbitrage => {
            let net_positive = net_positive_usd(per_asset_net);
            StrategyPnLResult {
                realized_pnl_usd: net_positive - flash_loan_fees_usd - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

        // ---------------------------------------------------------------
        // FlashLoanLiquidation: collateral received - debt repaid - flash fees - gas.
        // ---------------------------------------------------------------
        SemanticStrategy::FlashLoanLiquidation => {
            let net_positive = net_positive_usd(per_asset_net);
            StrategyPnLResult {
                realized_pnl_usd: net_positive - flash_loan_fees_usd - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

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
        // Liquidation: collateral received - debt repaid - gas.
        // ---------------------------------------------------------------
        SemanticStrategy::Liquidation => {
            let net_positive = net_positive_usd(per_asset_net);
            StrategyPnLResult {
                realized_pnl_usd: net_positive - gas_cost_usd,
                unrealized_pnl_usd: 0.0,
                contains_open_exposure: false,
                contains_new_debt: false,
            }
        }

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

/// Sum of positive USD values from priced assets (net gain).
fn net_positive_usd(per_asset_net: &[AssetPnL]) -> f64 {
    per_asset_net
        .iter()
        .filter(|a| a.usd_value > 0.0 && a.valuation_method != ValuationMethod::Unpriced)
        .map(|a| a.usd_value)
        .sum()
}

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
