//! Runtime invariant checks for L7 PnL (spec Section 10).
//!
//! These log warnings — never panic — to keep production safe.

use crate::pnl::types::{TransactionPnL, ValuationMethod};
use crate::semantic::SemanticStrategy;

/// Violation record for audit trail.
#[derive(Debug)]
pub struct InvariantViolation {
    pub rule: &'static str,
    pub details: String,
}

/// Run all invariant checks. Returns a list of violations (empty = clean).
pub fn check_invariants(
    pnl: &TransactionPnL,
    strategy: Option<SemanticStrategy>,
    is_closed_cycle: bool,
) -> Vec<InvariantViolation> {
    let mut violations = Vec::new();
    let eps = 1e-6; // tolerance for f64 comparison

    let all_priced = pnl
        .per_asset_net
        .iter()
        .all(|a| a.valuation_method != ValuationMethod::Unpriced);

    let is_cycle_arb = is_closed_cycle
        && matches!(
            strategy,
            Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage)
        );

    // 1. strategy_net <= net_balance_change (not valid for closed-cycle arbitrage)
    if !is_cycle_arb
        && all_priced
        && pnl.strategy_net_after_costs_usd > pnl.net_balance_change_usd + eps
    {
        violations.push(InvariantViolation {
            rule: "strategy_net <= nbc",
            details: format!(
                "strategy_net={:.6} > nbc={:.6}",
                pnl.strategy_net_after_costs_usd, pnl.net_balance_change_usd
            ),
        });
    }

    // 2. When no debt and no open exposure and all assets priced:
    //    strategy_net == nbc - gas (flash-funded strategies subtract fees separately).
    let flash_fees_in_strategy = matches!(
        strategy,
        Some(SemanticStrategy::FlashLoanArbitrage | SemanticStrategy::FlashLoanLiquidation)
    );
    if !is_cycle_arb
        && !pnl.contains_new_debt
        && !pnl.contains_open_exposure
        && all_priced
        && !flash_fees_in_strategy
    {
        let expected = pnl.net_balance_change_usd - pnl.gas_cost_usd;
        if (pnl.strategy_net_after_costs_usd - expected).abs() > eps {
            violations.push(InvariantViolation {
                rule: "strategy_net == nbc - gas (no debt/exposure)",
                details: format!(
                    "strategy_net={:.6} expected={:.6} (nbc={:.6} gas={:.6})",
                    pnl.strategy_net_after_costs_usd,
                    expected,
                    pnl.net_balance_change_usd,
                    pnl.gas_cost_usd
                ),
            });
        }
    }

    // 3. Borrow tx must never produce positive strategy_net.
    if strategy == Some(SemanticStrategy::Borrow) && pnl.strategy_net_after_costs_usd > eps {
        violations.push(InvariantViolation {
            rule: "borrow strategy_net <= 0",
            details: format!("strategy_net={:.6}", pnl.strategy_net_after_costs_usd),
        });
    }

    // 4. Wrap/Unwrap must never produce positive strategy_net.
    if matches!(
        strategy,
        Some(SemanticStrategy::Wrap) | Some(SemanticStrategy::Unwrap)
    ) && pnl.strategy_net_after_costs_usd > eps
    {
        violations.push(InvariantViolation {
            rule: "wrap/unwrap strategy_net <= 0",
            details: format!("strategy_net={:.6}", pnl.strategy_net_after_costs_usd),
        });
    }

    // 5. Flash principal exclusion — verified by net delta logic (structural).
    //    No runtime check needed; principal cancels in FlowState.

    // 6. Gas always reduces PnL: strategy_net <= nbc - gas (when all priced).
    //    Skip for closed-cycle arbitrage because strategy net is execution-based.
    if !is_cycle_arb
        && all_priced
        && pnl.strategy_net_after_costs_usd > pnl.net_balance_change_usd - pnl.gas_cost_usd + eps
    {
        violations.push(InvariantViolation {
            rule: "gas reduces pnl",
            details: format!(
                "strategy_net={:.6} > nbc-gas={:.6}",
                pnl.strategy_net_after_costs_usd,
                pnl.net_balance_change_usd - pnl.gas_cost_usd
            ),
        });
    }

    // 7. Unpriced assets must not silently default to zero.
    for a in &pnl.per_asset_net {
        if a.valuation_method == ValuationMethod::Unpriced && a.confidence != 0.0 {
            violations.push(InvariantViolation {
                rule: "unpriced confidence == 0",
                details: format!(
                    "asset {:?} unpriced but confidence={:.4}",
                    a.asset, a.confidence
                ),
            });
        }
    }

    // 8. LP sanity: if LiquidityProvision, nbc should be near zero.
    if strategy == Some(SemanticStrategy::LiquidityProvision) && all_priced {
        if pnl.net_balance_change_usd.abs() > pnl.gas_cost_usd + 100.0 {
            violations.push(InvariantViolation {
                rule: "lp nbc near zero",
                details: format!(
                    "nbc={:.6} (expected near zero for LP deposit)",
                    pnl.net_balance_change_usd
                ),
            });
        }
    }

    // 9. Execution PnL divergence: warn when execution_pnl exceeds 1000× nbc.
    //    This catches post-cap values that are still unusual and flags potential
    //    valuation-layer issues for investigation.
    let nbc_ref = pnl.net_balance_change_usd.abs().max(pnl.gas_cost_usd);
    if nbc_ref > 1e-9 && pnl.execution_pnl_usd.abs() > nbc_ref * 1000.0 {
        violations.push(InvariantViolation {
            rule: "execution_pnl divergence",
            details: format!(
                "execution_pnl={:.2} diverges >1000× from reference={:.2}",
                pnl.execution_pnl_usd, nbc_ref
            ),
        });
    }

    violations
}
