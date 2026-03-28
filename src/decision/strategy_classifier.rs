use crate::pnl::derived::DerivedMetrics;
use crate::{SemanticClassification, SemanticStrategy};

use super::types::StrategyClass;

pub fn classify_strategy(
    semantic: &SemanticClassification,
    derived: Option<&DerivedMetrics>,
) -> StrategyClass {
    if let Some(strategy) = semantic.semantic_strategy {
        return match strategy {
            SemanticStrategy::OneSidedOutflow => StrategyClass::TransferLike,
            SemanticStrategy::SpotTrade | SemanticStrategy::Wrap | SemanticStrategy::Unwrap => {
                StrategyClass::SwapLike
            }
            SemanticStrategy::LiquidityProvision
            | SemanticStrategy::LiquidityRemoval
            | SemanticStrategy::Borrow
            | SemanticStrategy::Repay
            | SemanticStrategy::LeverageLoop
            | SemanticStrategy::Arbitrage
            | SemanticStrategy::Liquidation
            | SemanticStrategy::FlashLoanLiquidation
            | SemanticStrategy::FlashLoanArbitrage
            | SemanticStrategy::FlashLoanLeverage => StrategyClass::PositionManagement,
        };
    }

    if let Some(metrics) = derived {
        if metrics.composite || metrics.hop_count >= 3 {
            return StrategyClass::PositionManagement;
        }
        if metrics.hop_count > 0 {
            return StrategyClass::SwapLike;
        }
    }

    StrategyClass::Unknown
}
