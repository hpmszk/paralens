//! Human-readable labels for customer-facing output.
//!
//! The engine speaks in `IntentKind` enum variants (`AggregatedSwap`,
//! `NativeUnwrapOnly`, ...). Those are precise but opaque to a finance/ops
//! reader. This module maps every variant to a plain-English category a
//! non-engineer can scan in a spreadsheet.

use crate::l4_meaning::MotifKind;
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

/// A short, human-readable label for an L4 motif — the semantic unit of one step
/// in the execution timeline.
///
/// Covers every [`MotifKind`] variant so a step never falls back to a
/// debug-formatted enum name. Keep this exhaustive — adding a new `MotifKind`
/// without a label here will fail to compile, which is intentional.
#[must_use]
pub fn motif_label(kind: MotifKind) -> &'static str {
    match kind {
        // Transfers
        MotifKind::LinearTransfer => "Transfer",

        // Exchanges / swaps
        MotifKind::StructuralExchange => "Swap",
        MotifKind::ProtocolSwap => "Swap",
        MotifKind::StructuralSplitExchange => "Split swap",
        MotifKind::ProtocolSplitSwap => "Split swap",
        MotifKind::StructuralMultiHopExchange => "Multi-hop swap",
        MotifKind::ProtocolMultiHopExchange => "Multi-hop swap",
        MotifKind::CrossPoolPriceConvergence => "Cross-pool route",
        MotifKind::CyclicExchange => "Cyclic swap",
        MotifKind::ClosedValueFlow => "Closed value flow",
        MotifKind::CyclicArbitrage => "Arbitrage cycle",

        // Wrap / unwrap (usually subordinated mechanisms)
        MotifKind::IdentityWrap => "Wrap ETH",
        MotifKind::IdentityUnwrap => "Unwrap ETH",

        // Loans
        MotifKind::StructuralRoundTrip => "Borrow / repay",
        MotifKind::FlashLoan => "Flash loan",
        MotifKind::LoanRefinanced => "Loan refinance",

        // Liquidity & lending
        MotifKind::LiquidityAdd => "Liquidity add",
        MotifKind::LiquidityRemove => "Liquidity remove",
        MotifKind::LiquidationArbitrage => "Liquidation arbitrage",
        MotifKind::LendingDeposit => "Lending deposit",
        MotifKind::LendingWithdraw => "Lending withdraw",
        MotifKind::Borrow => "Borrow",
        MotifKind::Repay => "Repay",
        MotifKind::Liquidate => "Liquidation",

        // Bridge
        MotifKind::BridgeDepositLocal => "Bridge deposit",
        MotifKind::BridgeWithdrawLocal => "Bridge withdraw",

        // NFT
        MotifKind::NftSale => "NFT sale",
        MotifKind::NftPaymentCandidate => "NFT payment",

        // Approvals & authorizations
        MotifKind::ApprovalGrant => "Approval granted",
        MotifKind::ApprovalRevoke => "Approval revoked",
        MotifKind::ApprovalForAllGrant => "Operator approval",
        MotifKind::Permit => "Permit signed",

        // Intent orders
        MotifKind::DexLimitOrderPlacement => "Limit order placed",

        // Markers
        MotifKind::TransactionReverted => "Reverted",
    }
}

/// Prettify a registry protocol id (e.g. `"uniswap_v3"`) into a display name
/// (e.g. `"Uniswap v3"`). Known protocols get curated names; anything else is
/// title-cased from its snake_case id so the timeline never shows a raw id.
#[must_use]
pub fn protocol_label(protocol_id: &str) -> String {
    match protocol_id {
        "weth" => "WETH".to_string(),
        "permit2" => "Permit2".to_string(),
        "uniswap_v2" => "Uniswap v2".to_string(),
        "uniswap_v3" => "Uniswap v3".to_string(),
        "uniswap_v4" => "Uniswap v4".to_string(),
        "uniswap_universal_router" => "Uniswap (Universal Router)".to_string(),
        "aave_v2" => "Aave v2".to_string(),
        "aave_v3" => "Aave v3".to_string(),
        "curve" => "Curve".to_string(),
        "balancer_v2" => "Balancer v2".to_string(),
        "compound_v2" => "Compound v2".to_string(),
        "compound_v3" => "Compound v3".to_string(),
        "maker" => "Maker".to_string(),
        "cow" | "cow_protocol" => "CoW Protocol".to_string(),
        "0x" | "zerox" => "0x".to_string(),
        "sushiswap" => "SushiSwap".to_string(),
        "pancakeswap" => "PancakeSwap".to_string(),
        other => title_case_id(other),
    }
}

/// Title-case a snake_case identifier, preserving a trailing `vN` version token
/// in lowercase (e.g. `"some_protocol_v2"` → `"Some Protocol v2"`).
fn title_case_id(id: &str) -> String {
    id.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let is_version = word.len() >= 2
                && word.starts_with('v')
                && word[1..].chars().all(|c| c.is_ascii_digit());
            if is_version {
                word.to_string()
            } else {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_label_curated_and_fallback() {
        assert_eq!(protocol_label("uniswap_v3"), "Uniswap v3");
        assert_eq!(protocol_label("cow_protocol"), "CoW Protocol");
        // Unknown ids are title-cased with the version token preserved.
        assert_eq!(protocol_label("some_new_dex_v2"), "Some New Dex v2");
    }

    #[test]
    fn every_motif_label_is_non_empty_and_human() {
        for kind in [
            MotifKind::ProtocolSwap,
            MotifKind::FlashLoan,
            MotifKind::DexLimitOrderPlacement,
            MotifKind::ApprovalGrant,
            MotifKind::IdentityWrap,
        ] {
            let label = motif_label(kind);
            assert!(!label.is_empty());
        }
    }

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
