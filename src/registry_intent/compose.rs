use crate::semantic::SemanticStrategy;

use super::{Direction, RegistryIntent, RegistryIntentScore};

fn intent_priority(intent: RegistryIntent) -> usize {
    match intent {
        RegistryIntent::CexInteraction(Direction::Out) => 0,
        RegistryIntent::CexInteraction(Direction::In) => 1,
        RegistryIntent::BridgeInteraction(Direction::Out) => 2,
        RegistryIntent::BridgeInteraction(Direction::In) => 3,
        RegistryIntent::AggregatorRouted => 4,
        RegistryIntent::DexRouted => 5,
        RegistryIntent::NftTrade => 6,
        RegistryIntent::LendingInteraction(Direction::Out) => 7,
        RegistryIntent::LendingInteraction(Direction::In) => 8,
        RegistryIntent::LendingInteraction(Direction::Both) => 9,
        RegistryIntent::VaultInteraction(_) => 10,
        RegistryIntent::LstInteraction(_) => 11,
        RegistryIntent::PerpsInteraction => 12,
        RegistryIntent::BridgeInteraction(Direction::Both) => 13,
        RegistryIntent::CexInteraction(Direction::Both) => 14,
        RegistryIntent::LendingInteraction(Direction::None) => 15,
        RegistryIntent::BridgeInteraction(Direction::None) => 16,
        RegistryIntent::CexInteraction(Direction::None) => 17,
    }
}

fn intent_label(intent: RegistryIntent) -> &'static str {
    match intent {
        RegistryIntent::CexInteraction(Direction::Out) => "CexDeposit",
        RegistryIntent::CexInteraction(Direction::In) => "CexWithdraw",
        RegistryIntent::CexInteraction(Direction::Both) => "CexInteraction",
        RegistryIntent::CexInteraction(Direction::None) => "CexInteraction",
        RegistryIntent::BridgeInteraction(Direction::Out) => "BridgeDeposit",
        RegistryIntent::BridgeInteraction(Direction::In) => "BridgeWithdraw",
        RegistryIntent::BridgeInteraction(Direction::Both) => "BridgeInteraction",
        RegistryIntent::BridgeInteraction(Direction::None) => "BridgeInteraction",
        RegistryIntent::NftTrade => "NftTrade",
        RegistryIntent::VaultInteraction(Direction::Out) => "VaultDeposit",
        RegistryIntent::VaultInteraction(Direction::In) => "VaultWithdraw",
        RegistryIntent::VaultInteraction(Direction::Both) => "VaultRebalance",
        RegistryIntent::VaultInteraction(Direction::None) => "VaultInteraction",
        RegistryIntent::LstInteraction(Direction::Out) => "LstStake",
        RegistryIntent::LstInteraction(Direction::In) => "LstUnstake",
        RegistryIntent::LstInteraction(Direction::Both) => "LstInteraction",
        RegistryIntent::LstInteraction(Direction::None) => "LstInteraction",
        RegistryIntent::LendingInteraction(Direction::Out) => "LendingSupply",
        RegistryIntent::LendingInteraction(Direction::In) => "LendingWithdraw",
        RegistryIntent::LendingInteraction(Direction::Both) => "LendingBorrowRepayLoop",
        RegistryIntent::LendingInteraction(Direction::None) => "LendingInteraction",
        RegistryIntent::PerpsInteraction => "PerpsInteraction",
        RegistryIntent::AggregatorRouted => "AggregatorSwap",
        RegistryIntent::DexRouted => "DexSwap",
    }
}

fn base_label(base: Option<SemanticStrategy>) -> &'static str {
    match base {
        Some(SemanticStrategy::SpotTrade) => "SpotTrade",
        Some(SemanticStrategy::LiquidityProvision) => "LiquidityProvision",
        Some(SemanticStrategy::LiquidityRemoval) => "LiquidityRemoval",
        Some(SemanticStrategy::Borrow) => "Borrow",
        Some(SemanticStrategy::Repay) => "Repay",
        Some(SemanticStrategy::LeverageLoop) => "LeverageLoop",
        Some(SemanticStrategy::OneSidedOutflow) => "OneSidedOutflow",
        Some(SemanticStrategy::Arbitrage) => "Arbitrage",
        Some(SemanticStrategy::Liquidation) => "Liquidation",
        Some(SemanticStrategy::Wrap) => "Wrap",
        Some(SemanticStrategy::Unwrap) => "Unwrap",
        Some(SemanticStrategy::FlashLoanLiquidation) => "FlashLoanLiquidation",
        Some(SemanticStrategy::FlashLoanArbitrage) => "FlashLoanArbitrage",
        Some(SemanticStrategy::FlashLoanLeverage) => "FlashLoanLeverage",
        None => "Unknown",
    }
}

/// Compose L6A + L6B into user-facing intent.
/// Sort by (confidence DESC, priority ASC), then first match wins.
pub fn compose_intent_label(
    base: Option<SemanticStrategy>,
    intents: &[RegistryIntentScore],
) -> String {
    if intents.is_empty() {
        return base_label(base).to_string();
    }

    let mut ranked: Vec<&RegistryIntentScore> = intents.iter().collect();
    ranked.sort_by(|a, b| {
        b.confidence
            .total_cmp(&a.confidence)
            .then_with(|| intent_priority(a.intent).cmp(&intent_priority(b.intent)))
    });

    intent_label(ranked[0].intent).to_string()
}

#[cfg(test)]
mod tests {
    use crate::semantic::SemanticStrategy;

    use super::{compose_intent_label, Direction, RegistryIntent, RegistryIntentScore};

    #[test]
    fn compose_prefers_higher_confidence() {
        let label = compose_intent_label(
            Some(SemanticStrategy::SpotTrade),
            &[
                RegistryIntentScore {
                    intent: RegistryIntent::CexInteraction(Direction::Out),
                    confidence: 0.6,
                },
                RegistryIntentScore {
                    intent: RegistryIntent::BridgeInteraction(Direction::Out),
                    confidence: 0.9,
                },
            ],
        );
        assert_eq!(label, "BridgeDeposit");
    }
}
