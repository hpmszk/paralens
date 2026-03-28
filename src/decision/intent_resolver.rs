use crate::registry::ProtocolCategory;
use crate::registry_intent::RegistrySignals;
use crate::semantic::ClassificationConfidence;
use crate::{SemanticClassification, SemanticStrategy};
use crate::stratergy_topology::TopologyKind;

use super::types::CanonicalIntent;

pub fn resolve_intent(
    semantic: &SemanticClassification,
    registry_signals: Option<&RegistrySignals>,
) -> (CanonicalIntent, f64) {
    let ambiguous = semantic.strategy_result.ambiguous;
    let intent = match semantic.semantic_strategy {
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage) => {
            CanonicalIntent::Extract
        }
        Some(SemanticStrategy::Liquidation | SemanticStrategy::FlashLoanLiquidation) => {
            CanonicalIntent::Extract
        }
        Some(SemanticStrategy::FlashLoanLeverage | SemanticStrategy::LeverageLoop) => {
            CanonicalIntent::PositionManage
        }
        Some(SemanticStrategy::SpotTrade | SemanticStrategy::Wrap | SemanticStrategy::Unwrap) => {
            CanonicalIntent::Swap
        }
        Some(SemanticStrategy::LiquidityProvision) => CanonicalIntent::ProvideLiquidity,
        Some(SemanticStrategy::LiquidityRemoval) => CanonicalIntent::WithdrawLiquidity,
        Some(SemanticStrategy::Borrow) => CanonicalIntent::Borrow,
        Some(SemanticStrategy::Repay) => CanonicalIntent::Repay,
        Some(SemanticStrategy::OneSidedOutflow) => resolve_onesided(registry_signals),
        None => resolve_from_topology(semantic, registry_signals),
    };

    let confidence = base_confidence(semantic.strategy_result.confidence, ambiguous);
    (intent, confidence)
}

fn resolve_onesided(registry_signals: Option<&RegistrySignals>) -> CanonicalIntent {
    if let Some(signals) = registry_signals {
        if signals.categories_hit.contains(&ProtocolCategory::Bridge) {
            return CanonicalIntent::Bridge;
        }
    }
    CanonicalIntent::Transfer
}

fn resolve_from_topology(
    semantic: &SemanticClassification,
    registry_signals: Option<&RegistrySignals>,
) -> CanonicalIntent {
    match semantic.structural_profile.topology {
        TopologyKind::PureTransfer => resolve_onesided(registry_signals),
        TopologyKind::SingleExchange | TopologyKind::MultiExchange => CanonicalIntent::Swap,
        TopologyKind::RoundTrip => CanonicalIntent::PositionManage,
        TopologyKind::Complex => CanonicalIntent::PositionManage,
        TopologyKind::MultiTransfer => CanonicalIntent::Transfer,
    }
}

fn base_confidence(confidence: ClassificationConfidence, ambiguous: bool) -> f64 {
    let base = match confidence {
        ClassificationConfidence::High => 0.95,
        ClassificationConfidence::Medium => 0.70,
        ClassificationConfidence::Low => 0.40,
    };
    if ambiguous {
        (base - 0.30_f64).max(0.10_f64)
    } else {
        base
    }
}
