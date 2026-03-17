//! Layer 6A — Economic causal narrative types (multi-dimensional, registry-free).
//!
//! Each dimension is computed independently from L3/L4 flow invariants.

use alloy_primitives::U256;

use crate::engine::AssetId;

/// Funding mechanism: None, flash loan (with amounts), pre-funded, or mixed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FundingStrategy {
    None,
    FlashLoan {
        asset: AssetId,
        borrowed: U256,
        repaid: U256,
        fee: U256,
    },
    PreFunded,
    Mixed,
}

/// Capital source and closure (borrowed, external required, atomic closure).
///
/// Together with `FundingStrategy` and `CoreStrategy`, this is the **funding/mechanism slice**
/// of the `(strategy, funding, outcome)` taxonomy:
///
/// - `SemanticStrategy` / `CoreStrategy` → intent / structural strategy.
/// - `FundingStrategy` / `CapitalModel` / `EconomicMeta.capital_source` → how capital is
///   obtained and whether the tx closes atomically.
/// - Outcome is handled separately in flow outcome (`stratergy_topology::OutcomeKind`) and
///   economic PnL (`pnl::TransactionPnL` + `pnl::derived::DerivedMetrics`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapitalModel {
    pub borrowed_capital: bool,
    pub external_capital_required: bool,
    pub atomic_closure: bool,
}

/// Core economic strategy (independent of funding).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoreStrategy {
    Arbitrage,
    Swap,
    Liquidation,
    BorrowOnly,
    RepayOnly,
    TransferOnly,
    MultiHopTrade,
    Unknown,
}

/// Supply effect from L4 Mint/Burn primitives (Layer 6A enum).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NarrativeSupplyEffect {
    None,
    Mint,
    Burn,
    MintAndBurn,
}

/// Multi-dimensional strategy: each dimension computed independently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrategyDimensions {
    pub core_strategy: CoreStrategy,
    pub funding_strategy: FundingStrategy,
    pub capital_model: CapitalModel,
    pub supply_effect: NarrativeSupplyEffect,
}

/// One step in the exchange route (input_asset -> output_asset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteStep {
    pub input_asset: AssetId,
    pub output_asset: AssetId,
}

/// Profit in one asset (initiator net delta > 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfitSummary {
    pub asset: AssetId,
    pub amount: alloy_primitives::I256,
}

/// Economic causal narrative: strategy dimensions, ordered route, profit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EconomicNarrative {
    pub strategy: StrategyDimensions,
    pub route: Vec<RouteStep>,
    pub profit: Vec<ProfitSummary>,
}
