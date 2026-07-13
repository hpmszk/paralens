//! ParaLens protocol-intelligence layer — the top of the transaction → wallet →
//! **protocol** stack.
//!
//! A *protocol* is a named set of on-chain contracts. This crate aggregates all
//! activity touching that set, reusing the `paralens` core engine
//! (`analyze_transaction`) and the wallet-layer analytics, and turns it into the
//! product surfaces protocol teams pay for:
//!
//! * **Usage & flow intelligence** — what is actually happening in the protocol
//!   (ABI-decoded, dollar-denominated, per market/token/day).
//! * **Smart money & top wallets** — who the important users are, ranked by
//!   phantom-free (sellable) position quality and behavioral archetype.
//!
//! Morpho is the first modeled protocol. The `protocol` abstraction is
//! deliberately generic so later protocols are additive, not forks.

pub mod activity;
pub mod baseline;
pub mod book;
pub mod brief;
pub mod cohort;
pub mod definition;
pub mod enrich;
pub mod findings;
pub mod liquidations;
pub mod markets;
pub mod profile;
pub mod report;
pub mod smart_money;
pub mod usage;
pub mod vaults;

pub use activity::{load_protocol_txs_from_csv, ProtocolTx, TxMorphoAction};
pub use baseline::{
    detect_and_update, detect_wallet_deviations, BaselineStore, Deviation, BAD_DEBT_MIN_USD,
    MARKET_FLOW_FLOOR_USD, MIN_BASELINE_DAYS, ROTATION_MIN_USD,
};
pub use book::{build_book_report, BookReport};
pub use brief::render_brief;
pub use cohort::{classify_cohort, Cohort, CohortCall};
pub use definition::{ProtocolDefinition, ProtocolId};
pub use enrich::{build_enriched_users, build_users, EnrichedUser, UsersSection};
pub use findings::{build_findings, Finding};
pub use liquidations::{
    build_liquidations, LiquidationForensics, LiquidationMarketStat, LiquidatorStat,
};
pub use markets::{build_markets, MarketConcentration, MarketRollup, WithdrawalVelocity};
pub use profile::{
    build_wallet_profiles, ArchetypeCall, DailyWalletActivity, MarketStint, ReconcileSummary,
    WalletProfile,
};
pub use report::{DataQuality, ProtocolIntelReport, ProtocolMeta, RiskSummary};
pub use smart_money::{build_smart_money, SmartMoneyEntry};
pub use usage::{build_usage, DailyActivity, ProtocolUsage, RankedCount};
pub use vaults::{build_vaults, AllocationChange, VaultRollup};
