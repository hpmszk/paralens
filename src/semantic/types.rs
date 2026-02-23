//! Layer 6 — Semantic attribution types.
//!
//! Strict separation: static category (what the address *is*) vs capability (can it act?) vs
//! transaction role (what it did in this tx). Protocol infrastructure is never an economic actor.

use alloy_primitives::Address;

use crate::engine::PrimitiveKind;

/// Static registry dimension: what the address *is*. Populated from Address Registry only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddressCategory {
    Exchange,
    Custodian,
    Treasury,
    Governance,
    MEVBot,
    KnownBot,
    DexPool,
    LendingProtocol,
    BridgeContract,
    StakingContract,
    TokenContract,
    Multisig,
    SmartWallet,
    Infrastructure,
    Unknown,
}

/// Capability dimension: can this address behave as an economic agent?
/// Derived from AddressCategory; protocol contracts map to None (infrastructure).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActorType {
    ExternallyOwnedAccount,
    CustodialExchange,
    AutomatedBot,
    DAO,
    TreasuryWallet,
    SmartWalletActor,
    UnknownActor,
}

/// Context dimension: role played in *this* transaction. Computed per tx.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransactionRole {
    Initiator,
    Counterparty,
    Infrastructure,
}

/// Behavioral classification inferred from primitive pattern + flow (Layer 6A, label-free).
/// Deterministic. GovernanceAction is not produced by the economic engine; use ActorType::DAO for governance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SemanticStrategy {
    SpotTrade,
    LiquidityProvision,
    LiquidityRemoval,
    Borrow,
    Repay,
    LeverageLoop,
    /// One-sided outflow (initiator net negative, SingleAssetOutflow). Structurally indistinguishable
    /// from donation, CEX deposit, or bridge; 6B can enrich as bridge when counterparty is BridgeContract.
    OneSidedOutflow,
    Arbitrage,
    Liquidation,
    /// Not inferred from flow; governance is actor attribution (initiator category) only.
    GovernanceAction,
    /// Wrap: e.g. deposit ETH → WETH (Mint to initiator + one negative asset).
    Wrap,
    /// Unwrap: e.g. burn WETH → receive ETH (Burn from initiator + one positive asset).
    Unwrap,
    /// Flash loan: initiator has RoundTripSameAsset (same-tx borrow and repay).
    FlashLoan,
}

/// One counterparty in a transaction: address, its static category, and role in this tx.
#[derive(Clone, Debug)]
pub struct CounterpartyInfo {
    pub address: Address,
    pub category: AddressCategory,
    pub role: TransactionRole,
}

/// Layer 6 output: primitive kind, initiator with actor type, counterparties, optional strategy.
#[derive(Clone, Debug)]
pub struct SemanticClassification {
    pub primitive: PrimitiveKind,
    pub initiator: Address,
    pub initiator_actor_type: ActorType,
    pub counterparties: Vec<CounterpartyInfo>,
    pub semantic_strategy: Option<SemanticStrategy>,
}

impl AddressCategory {
    /// Parse from registry CSV string; defaults to Unknown for unknown or empty.
    pub fn from_registry_str(s: &str) -> Self {
        let s = s.trim().to_lowercase();
        let s = s.as_str();
        match s {
            "exchange" => AddressCategory::Exchange,
            "custodian" => AddressCategory::Custodian,
            "treasury" => AddressCategory::Treasury,
            "governance" => AddressCategory::Governance,
            "mevbot" => AddressCategory::MEVBot,
            "knownbot" => AddressCategory::KnownBot,
            "dexpool" => AddressCategory::DexPool,
            "lendingprotocol" => AddressCategory::LendingProtocol,
            "bridgecontract" => AddressCategory::BridgeContract,
            "stakingcontract" => AddressCategory::StakingContract,
            "tokencontract" => AddressCategory::TokenContract,
            "multisig" => AddressCategory::Multisig,
            "smartwallet" => AddressCategory::SmartWallet,
            "infrastructure" => AddressCategory::Infrastructure,
            _ => AddressCategory::Unknown,
        }
    }
}
