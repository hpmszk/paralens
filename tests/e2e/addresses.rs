//! Curated mainnet address registry for E2E testing.
//!
//! 10 addresses chosen to collectively exercise all 14 SCORE v2 scorers.
//! Each address targets specific strategy archetypes based on known on-chain behavior.

use paralens::SemanticStrategy;

#[derive(Clone, Debug)]
pub struct TestAddress {
    pub address: &'static str,
    pub label: &'static str,
    pub expected_strategies: Vec<SemanticStrategy>,
    pub description: &'static str,
}

/// All 10 curated test addresses.
///
/// Strategy coverage matrix:
///   FlashLoanArbitrage      -> #1 flashloan_arb_bot
///   FlashLoanLiquidation    -> #1 flashloan_arb_bot, #3 liquidation_bot
///   FlashLoanLeverage       -> #8 flash_leverage_user
///   Arbitrage               -> #2 mev_arb_searcher
///   Liquidation             -> #3 liquidation_bot
///   LeverageLoop            -> #8 flash_leverage_user
///   LiquidityProvision      -> #4 lp_manager
///   LiquidityRemoval        -> #4 lp_manager
///   Wrap                    -> #5 weth_wrapper
///   Unwrap                  -> #5 weth_wrapper
///   Borrow                  -> #6 aave_borrower
///   Repay                   -> #6 aave_borrower
///   SpotTrade               -> #7 dex_aggregator_user, #10 multihop_swapper
///   OneSidedOutflow         -> #9 cex_hot_wallet
pub fn all_test_addresses() -> Vec<TestAddress> {
    vec![
        TestAddress {
            address: "0x56178a0d5F301bAf6CF3e1Cd53d9863437345Bf9",
            label: "flashloan_arb_bot",
            expected_strategies: vec![
                SemanticStrategy::FlashLoanArbitrage,
                SemanticStrategy::FlashLoanLiquidation,
            ],
            description: "Aave V3 flash loan arbitrage bot — RoundTrip + multi-Exchange + profit",
        },
        TestAddress {
            address: "0x9799b475dEC92Bd99bbdd943013325C36157f383",
            label: "mev_arb_searcher",
            expected_strategies: vec![SemanticStrategy::Arbitrage],
            description: "MEV searcher using own capital — multi-exchange cycle, no round-trip",
        },
        TestAddress {
            address: "0xAe2Fc483527B8EF99EB5D9B44875F005ba1FaE13",
            label: "liquidation_bot",
            expected_strategies: vec![
                SemanticStrategy::Liquidation,
                SemanticStrategy::FlashLoanLiquidation,
            ],
            description: "Aave/Compound liquidation bot — Burn + Exchange + initiator profit",
        },
        TestAddress {
            address: "0x741AA7CFB2c7bF2A1E7D4dA2e3Df6a56cA4131F3",
            label: "lp_manager",
            expected_strategies: vec![
                SemanticStrategy::LiquidityProvision,
                SemanticStrategy::LiquidityRemoval,
            ],
            description: "Uniswap V3 LP manager — multi-asset outflow + Mint / Burn + multi-asset inflow",
        },
        TestAddress {
            address: "0x2fEb1512183545f48f6b9C5b4EbfCaF49CfCa6F3",
            label: "weth_wrapper",
            expected_strategies: vec![SemanticStrategy::Wrap, SemanticStrategy::Unwrap],
            description: "WETH deposit/withdraw user — near-equal raw amounts + ETH/WETH pair",
        },
        TestAddress {
            address: "0x030bA81f1c18d280636F32af80b9AAd02Cf0854e",
            label: "aave_borrower",
            expected_strategies: vec![SemanticStrategy::Borrow, SemanticStrategy::Repay],
            description: "Aave aWETH token borrower — Mint + no Exchange + net positive (Borrow) / Burn + net negative (Repay)",
        },
        TestAddress {
            address: "0xDef171Fe48CF0115B1d80b88dc8eAB59176FEe57",
            label: "dex_aggregator_user",
            expected_strategies: vec![SemanticStrategy::SpotTrade],
            description: "Paraswap router user — Exchange + 1-in-1-out + price transformation",
        },
        TestAddress {
            address: "0xA69babEF1cA67A37Ffaf7a485DfFF3382056e78C",
            label: "flash_leverage_user",
            expected_strategies: vec![
                SemanticStrategy::FlashLoanLeverage,
                SemanticStrategy::LeverageLoop,
            ],
            description: "Flash loan leverage user — RoundTrip + Mint + Exchange (FlashLoanLeverage) / Mint + multi-Exchange + own capital (LeverageLoop)",
        },
        TestAddress {
            address: "0x28C6c06298d514Db089934071355E5743bf21d60",
            label: "cex_hot_wallet",
            expected_strategies: vec![SemanticStrategy::OneSidedOutflow],
            description: "Binance hot wallet — initiator gross_in=0, net negative, no Exchange/Mint/Burn",
        },
        TestAddress {
            address: "0x3fC91A3afd70395Cd496C647d5a6CC9D4B2b7FAD",
            label: "multihop_swapper",
            expected_strategies: vec![SemanticStrategy::SpotTrade, SemanticStrategy::Arbitrage],
            description: "Uniswap Universal Router user — multi-hop swaps through multiple pools",
        },
    ]
}

/// Look up a TestAddress by label.
pub fn find_address(label: &str) -> Option<TestAddress> {
    all_test_addresses().into_iter().find(|a| a.label == label)
}

/// All 14 strategies in the SCORE v2 framework.
pub fn all_strategies() -> Vec<SemanticStrategy> {
    vec![
        SemanticStrategy::FlashLoanLiquidation,
        SemanticStrategy::FlashLoanArbitrage,
        SemanticStrategy::FlashLoanLeverage,
        SemanticStrategy::Liquidation,
        SemanticStrategy::Arbitrage,
        SemanticStrategy::LeverageLoop,
        SemanticStrategy::LiquidityProvision,
        SemanticStrategy::LiquidityRemoval,
        SemanticStrategy::Wrap,
        SemanticStrategy::Unwrap,
        SemanticStrategy::Borrow,
        SemanticStrategy::Repay,
        SemanticStrategy::SpotTrade,
        SemanticStrategy::OneSidedOutflow,
    ]
}
