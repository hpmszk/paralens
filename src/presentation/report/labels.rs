//! Human-readable labels for customer-facing output.
//!
//! The engine speaks in `IntentKind` enum variants (`AggregatedSwap`,
//! `NativeUnwrapOnly`, ...). Those are precise but opaque to a finance/ops
//! reader. This module maps every variant to a plain-English category a
//! non-engineer can scan in a spreadsheet.

use crate::l5_composition::IntentKind;

/// A short, human-readable category for a classified transaction.
///
/// Covers every [`IntentKind`] variant so the report never falls back to a
/// debug-formatted enum name. Keep this exhaustive — adding a new `IntentKind`
/// without a label here will fail to compile, which is intentional.
#[must_use]
pub fn intent_label(kind: IntentKind) -> &'static str {
    match kind {
        // Transfers / movement-only
        IntentKind::SimpleTransfer => "Transfer",
        IntentKind::BatchTransfer => "Batch transfer",
        IntentKind::NativeWrapOnly => "Wrap ETH",
        IntentKind::NativeUnwrapOnly => "Unwrap ETH",
        IntentKind::NonEconomic => "No value movement",
        IntentKind::ContractDeployment => "Contract deployment",
        IntentKind::ContractInteraction => "Contract interaction",

        // Trading
        IntentKind::Swap => "Swap",
        IntentKind::AggregatedSwap => "Swap (via aggregator)",
        IntentKind::StructuralExchangeOnly => "Swap (structural)",
        IntentKind::CyclicExchange => "Swap (cyclic)",
        IntentKind::DexLimitOrderPlacement => "Limit order placed",

        // DeFi positions
        IntentKind::LiquidityProvision => "LP add",
        IntentKind::LiquidityRemoval => "LP remove",
        IntentKind::LendingDeposit => "Lending deposit",
        IntentKind::LendingWithdraw => "Lending withdraw",
        IntentKind::Borrow => "Borrow",
        IntentKind::Repay => "Repay",
        IntentKind::Liquidation => "Liquidation",
        IntentKind::LeveragedPositionOpen => "Leverage open",
        IntentKind::LeveragedPositionClose => "Leverage close",
        IntentKind::LoanRefinanced => "Loan refinance",

        // Arbitrage / MEV
        IntentKind::Arbitrage => "Arbitrage",
        IntentKind::AtomicArbitrage => "Arbitrage (atomic)",
        IntentKind::FlashFundedArbitrage => "Arbitrage (flash-funded)",
        IntentKind::LiquidationArbitrage => "Liquidation arbitrage",
        IntentKind::MevBundle => "MEV bundle",
        IntentKind::TreasurySweep => "Treasury sweep",

        // Approvals
        IntentKind::ApprovalOnly => "Approval only",
        IntentKind::ApprovalAndAction => "Approval + action",

        // Bridge
        IntentKind::BridgeDeposit => "Bridge",
        IntentKind::BridgeOutLocal => "Bridge out",
        IntentKind::BridgeInLocal => "Bridge in",

        // NFT
        IntentKind::NftPurchase => "NFT purchase",
        IntentKind::NftSale => "NFT sale",
        IntentKind::NftTransfer => "NFT transfer",

        // Catch-alls
        IntentKind::Batch => "Batch / multi-action",
        IntentKind::UnknownComplexFlow => "Unclassified",
        IntentKind::TransactionReverted => "Reverted",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_is_non_empty_and_human() {
        // A representative sweep; the exhaustive `match` guarantees coverage at
        // compile time, this just guards against accidental empty strings.
        for kind in [
            IntentKind::Swap,
            IntentKind::AggregatedSwap,
            IntentKind::NativeUnwrapOnly,
            IntentKind::UnknownComplexFlow,
            IntentKind::Liquidation,
            IntentKind::BridgeDeposit,
        ] {
            let label = intent_label(kind);
            assert!(!label.is_empty());
            // Human labels never contain the raw debug separators.
            assert!(!label.contains('_'));
        }
    }
}
