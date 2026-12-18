//! Layer 6 transaction economic outcome.
//!
//! L6 is output-only. It consumes completed L1-L5 artifacts and emits exact
//! transaction-local economic facts: inventory deltas, position deltas,
//! structural profit, gas/fee costs, and optional policy-priced deltas.
//!
//! General realized and unrealized PnL are deliberately not computed here.
//! They require multi-transaction inventory and position state and belong to a
//! downstream accounting engine.

pub mod builder;
pub mod delta;
pub mod outcome;
pub mod policy;
pub mod position_delta;
pub mod refusal;
pub mod structural_profit;

pub use builder::{build_transaction_economic_outcome, EconomicOutcomeBuilder};
pub use delta::{
    extract_inventory_deltas, InventoryDelta, InventoryDeltaExtractor, InventoryDirection,
};
pub use outcome::{
    AccountingClaimKind, EconomicCost, EconomicCostKind, PricedDelta, RealizedPnl,
    RealizedPnlBasis, TransactionEconomicOutcome, TransactionOutcomeKind, TransactionValuator,
};
pub use policy::{
    EconomicPolicy, FeePolicy, GasAttribution, PinnedPrice, PriceConfidence, PricePolicy,
    PriceSnapshot,
};
pub use position_delta::{
    classify_intent_position_effect, classify_motif_position_effect, position_deltas_from_intents,
    position_deltas_from_motifs, AssetDelta, DebtDelta, PositionDelta, PositionDeltaClassifier,
    PositionEffect, PositionKey, PositionKind,
};
pub use refusal::{EconomicRefusal, EconomicRefusalReason};
pub use structural_profit::{
    extract_structural_profit, StructuralProfit, StructuralProfitExtractor,
};
