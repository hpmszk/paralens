//! Registry domain types for L4 semantic resolution.

use std::collections::BTreeMap;
use std::fmt;

use alloy_primitives::{Address, B256};
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Content-addressed snapshot identifier.
pub type RegistrySnapshotId = String;

/// Stable entry identifier assigned when loading a snapshot.
pub type RegistryEntryId = u32;

/// Block number at which a registry match is evaluated.
pub type BlockNumber = u64;

/// Protocol identifier as stored in the registry.
pub type ProtocolId = String;

/// Protocol action identifier as stored in the registry.
pub type ProtocolAction = String;

/// A complete immutable registry snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrySnapshot {
    #[serde(default)]
    pub id: RegistrySnapshotId,
    pub built_at_block: u64,
    #[serde(default)]
    pub contracts: Vec<ContractEntry>,
    #[serde(default)]
    pub events: Vec<EventEntry>,
    #[serde(default)]
    pub selectors: Vec<SelectorEntry>,
    #[serde(default)]
    pub capabilities: Vec<ProtocolCapability>,
    #[serde(default)]
    pub asset_relations: Vec<AssetRelation>,
    #[serde(default)]
    pub factories: Vec<FactoryEntry>,
    #[serde(default)]
    pub bridges: Vec<BridgeEntry>,
    #[serde(default)]
    pub aa_entrypoints: Vec<EntryPointEntry>,
    #[serde(default)]
    pub fingerprints: Vec<CodeHashFingerprint>,
}

/// Known contract address and role.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ContractEntry {
    #[serde(default)]
    pub id: RegistryEntryId,
    pub chain_id: u64,
    #[serde(with = "serde_address")]
    pub address: Address,
    pub protocol: ProtocolId,
    #[serde(default)]
    pub version: Option<String>,
    pub role: ContractRole,
    pub valid_from_block: u64,
    #[serde(default)]
    pub valid_to_block: Option<u64>,
    pub source: RegistrySourceKind,
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Known event topic and protocol action.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EventEntry {
    #[serde(default)]
    pub id: RegistryEntryId,
    #[serde(with = "serde_b256")]
    pub topic0: B256,
    pub signature: String,
    pub protocol: ProtocolId,
    pub action: ProtocolAction,
    #[serde(default)]
    pub semantic: EventSemantic,
    #[serde(default)]
    pub schema: Option<EventFieldSchema>,
    #[serde(default)]
    pub valid_emitter_roles: Vec<ContractRole>,
    #[serde(default = "default_curated_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_medium_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Known function selector and protocol action.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SelectorEntry {
    #[serde(default)]
    pub id: RegistryEntryId,
    #[serde(with = "serde_selector")]
    pub selector: [u8; 4],
    pub signature: String,
    pub protocol: ProtocolId,
    pub action: ProtocolAction,
    #[serde(default)]
    pub semantic: SelectorSemantic,
    #[serde(default)]
    pub arg_schema: Option<CallArgSchema>,
    #[serde(default)]
    pub valid_target_roles: Vec<ContractRole>,
    #[serde(default = "default_curated_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_low_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Protocol-level capabilities that guide semantic interpretation without
/// requiring every pool or route to be enumerated.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProtocolCapability {
    pub protocol: ProtocolId,
    #[serde(default)]
    pub provides: Vec<ProtocolCapabilityKind>,
    #[serde(default)]
    pub callback_selectors: Vec<String>,
    #[serde(default)]
    pub invariant_semantics: Vec<ProtocolInvariant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ProtocolCapabilityKind {
    Swap,
    FlashBorrow,
    Callback,
    PoolComposition,
    Router,
    Solver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ProtocolInvariant {
    BorrowRepaySameAsset,
    RepayGreaterThanOrEqualBorrow,
    PoolConservation,
}

/// Registered asset relationship.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AssetRelation {
    #[serde(default)]
    pub id: RegistryEntryId,
    pub chain_id: u64,
    pub asset: String,
    pub relation: AssetRelationKind,
    #[serde(default)]
    pub protocol: Option<ProtocolId>,
    #[serde(default, with = "serde_option_address")]
    pub controller: Option<Address>,
    #[serde(default)]
    pub underlying: Vec<String>,
    pub valid_from_block: u64,
    #[serde(default)]
    pub valid_to_block: Option<u64>,
    #[serde(default = "default_curated_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_high_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Known factory that can prove child contract roles at evidence time.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactoryEntry {
    #[serde(default)]
    pub id: RegistryEntryId,
    pub chain_id: u64,
    #[serde(with = "serde_address")]
    pub factory: Address,
    pub protocol: ProtocolId,
    #[serde(default)]
    pub version: Option<String>,
    pub child_role: ContractRole,
    #[serde(default, with = "serde_option_b256")]
    pub child_codehash: Option<B256>,
    #[serde(default, with = "serde_option_b256")]
    pub pool_created_event: Option<B256>,
    pub child_token_extraction: ChildTokenExtraction,
    #[serde(default = "default_curated_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_high_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Known local bridge endpoint.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BridgeEntry {
    #[serde(default)]
    pub id: RegistryEntryId,
    pub chain_id: u64,
    #[serde(with = "serde_address")]
    pub bridge: Address,
    pub protocol: ProtocolId,
    #[serde(default, with = "serde_b256_vec")]
    pub local_events: Vec<B256>,
    #[serde(default)]
    pub asset_map: Vec<(String, String)>,
    #[serde(default = "default_curated_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_high_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Registered ERC-4337 EntryPoint.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntryPointEntry {
    #[serde(default)]
    pub id: RegistryEntryId,
    pub chain_id: u64,
    #[serde(with = "serde_address")]
    pub address: Address,
    pub version: String,
    #[serde(with = "serde_b256")]
    pub user_operation_event_topic: B256,
    pub sender_field: FieldLocation,
    #[serde(default)]
    pub paymaster_field: Option<FieldLocation>,
    #[serde(default = "default_authoritative_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_high_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Codehash-level role fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CodeHashFingerprint {
    #[serde(default)]
    pub id: RegistryEntryId,
    #[serde(with = "serde_b256")]
    pub codehash: B256,
    pub role: ContractRole,
    #[serde(default)]
    pub protocol: Option<ProtocolId>,
    #[serde(default = "default_curated_source")]
    pub source: RegistrySourceKind,
    #[serde(default = "default_medium_confidence")]
    pub confidence: RegistryConfidence,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_note: Option<String>,
}

/// Deterministic semantic meaning of a registry event entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EventSemantic {
    Other,
    Transfer,
    Approval,
    ApprovalForAll,
    Permit,
    Swap,
    FlashLoan,
    CallbackSettlement,
    LoanRefinanced,
    Deposit,
    Withdraw,
    Borrow,
    Repay,
    Liquidation,
    WalletTaxSent,
    AddLiquidity,
    RemoveLiquidity,
    Mint,
    Burn,
    BridgeDepositLocal,
    BridgeWithdrawLocal,
    NftSale,
    UserOperation,
    Multicall,
    /// An intent/limit order placed on a DEX (e.g. CoW Protocol EthFlow). The
    /// asset is escrowed pending off-chain solver settlement in a later block;
    /// no swap executes in this transaction.
    OrderPlacement,
}

impl Default for EventSemantic {
    fn default() -> Self {
        Self::Other
    }
}

/// Deterministic semantic meaning of a function selector entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SelectorSemantic {
    Other,
    Swap,
    Multicall,
    UniversalRouterExecute,
    Permit,
    Wrap,
    Unwrap,
    Deposit,
    Withdraw,
    Borrow,
    Repay,
    FlashLoan,
    CallbackSettlement,
    LoanRefinanced,
    Liquidation,
    AddLiquidity,
    RemoveLiquidity,
    BridgeDepositLocal,
    BridgeWithdrawLocal,
    NftSale,
    AccountAbstraction,
}

impl Default for SelectorSemantic {
    fn default() -> Self {
        Self::Other
    }
}

/// Event field schema used by L4 semantic detectors for amount/address matching.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EventFieldSchema {
    #[serde(default)]
    pub fields: BTreeMap<SemanticField, FieldLocation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SemanticField {
    Liquidator,
    Borrower,
    User,
    Collateral,
    Debt,
    FromAsset,
    ToAsset,
    Sender,
    Receiver,
    AmountRepaid,
    AmountReceived,
    TaxId,
    TaxRecipient,
    TaxAmount,
    Asset,
    LpToken,
    /// A protocol-scoped market identifier carried raw as `bytes32` (e.g. Morpho
    /// Blue's market id in `topic1`). Extracted as `B256`, never an address.
    MarketId,
}

/// Function argument schema used by selector-aware semantic scopes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CallArgSchema {
    #[serde(default)]
    pub args: Vec<CallArg>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CallArg {
    pub name: String,
    pub abi_type: AbiFieldType,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AbiFieldType {
    Address,
    Bool,
    Bytes,
    Bytes32,
    Int128,
    Int256,
    String,
    Uint8,
    Uint16,
    Uint24,
    Uint32,
    Uint64,
    Uint128,
    Uint160,
    Uint256,
}

/// Semantic relation between an asset and underlying/controller assets.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AssetRelationKind {
    NativeWrapper,
    Erc4626Share,
    LpShare { pool: Address },
    DebtToken,
    CollateralReceipt,
    RebasingToken,
    FeeOnTransferToken,
    BridgeRepresentation,
    StakedDerivative,
    Synthetic,
    KnownStableUsd,
}

/// Contract role in the protocol registry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ContractRole {
    Router,
    Pool,
    Factory,
    Bridge,
    EntryPoint,
    Wrapper,
    LendingPool,
    Vault,
    FeeCollector,
    LiquidStakingToken,
    WithdrawalQueue,
    Gateway,
    Aggregator,
    Marketplace,
    Settlement,
    PositionManager,
    Token,
    Manager,
    /// A Uniswap V4 (or similar) hook contract: per-pool infrastructure that
    /// intermediates between the PoolManager and the caller. Never an economic
    /// actor.
    Hook,
    Unknown,
}

/// True for contract roles that are transaction *infrastructure* — never the
/// economic actor and, when on the `tx.to` path, transparent relays rather than
/// operators (routers, pools, managers, hooks, aggregators, …).
#[must_use]
pub fn is_infrastructure_role(role: &ContractRole) -> bool {
    matches!(
        role,
        ContractRole::Router
            | ContractRole::Pool
            | ContractRole::Factory
            | ContractRole::Bridge
            | ContractRole::EntryPoint
            | ContractRole::LendingPool
            | ContractRole::Vault
            | ContractRole::Gateway
            | ContractRole::Aggregator
            | ContractRole::Marketplace
            | ContractRole::Settlement
            | ContractRole::PositionManager
            | ContractRole::Manager
            | ContractRole::Hook
            | ContractRole::Token
            // A token wrapper (e.g. WETH) is a passive utility, never the economic
            // actor; when a user calls it directly (an unwrap) the actor is the EOA.
            | ContractRole::Wrapper
    )
}

/// Provenance category for a registry entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RegistrySourceKind {
    Authoritative,
    Curated,
    Inferred,
}

/// Registry match confidence.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RegistryConfidence {
    High,
    Medium,
    Low,
}

/// Evidence mechanism used for a registry reference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RegistryMatchKind {
    ContractAddress,
    CodeHash,
    FactoryDerived { factory: RegistryEntryId },
    EventTopic,
    EventTopicAndEmitterRole { role: ContractRole },
    FunctionSelector,
    AssetRelation,
    PoolComposition,
}

/// Reference to registry evidence used by L4.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RegistryEvidenceRef {
    pub entry: RegistryEntryId,
    pub matched_on: RegistryMatchKind,
    pub source: RegistrySourceKind,
    pub confidence: RegistryConfidence,
    pub valid_at: BlockNumber,
}

/// Conflict category between registry evidence refs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ConflictKind {
    ProtocolMismatch,
    RoleMismatch,
    VersionMismatch,
}

/// Target that a semantic annotation or conflict applies to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AnnotationTarget {
    Edge(u32),
    Frame(usize),
    Log(u32),
    Address(Address),
}

/// Pairwise conflict between registry evidence references.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RegistryConflict {
    pub target: AnnotationTarget,
    pub a: RegistryEvidenceRef,
    pub b: RegistryEvidenceRef,
    pub kind: ConflictKind,
}

/// Factory child token extraction strategy.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ChildTokenExtraction {
    UniswapV2,
    UniswapV3,
    BalancerV2,
    Generic,
}

/// Location of a field in a log payload.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FieldLocation {
    Topic(u8),
    Data,
    DataWord(u16),
    DataOffset(u16),
}

impl Serialize for FieldLocation {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            FieldLocation::Topic(index) => {
                serializer.serialize_newtype_variant("FieldLocation", 0, "Topic", index)
            }
            FieldLocation::Data => serializer.serialize_str("data"),
            FieldLocation::DataWord(index) => {
                serializer.serialize_newtype_variant("FieldLocation", 1, "DataWord", index)
            }
            FieldLocation::DataOffset(offset) => {
                serializer.serialize_newtype_variant("FieldLocation", 2, "DataOffset", offset)
            }
        }
    }
}

impl<'de> Deserialize<'de> for FieldLocation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(FieldLocationVisitor)
    }
}

struct FieldLocationVisitor;

impl<'de> Visitor<'de> for FieldLocationVisitor {
    type Value = FieldLocation;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a field location string alias or map such as { Topic: 1 }")
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        match value {
            "topic1" => Ok(FieldLocation::Topic(1)),
            "topic2" => Ok(FieldLocation::Topic(2)),
            "topic3" => Ok(FieldLocation::Topic(3)),
            "data" => Ok(FieldLocation::Data),
            other => Err(E::custom(format!("unknown field location alias {other:?}"))),
        }
    }

    fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
    where
        M: MapAccess<'de>,
    {
        let Some(key) = access.next_key::<String>()? else {
            return Err(serde::de::Error::custom("empty field location map"));
        };
        let location = match key.as_str() {
            "Topic" => FieldLocation::Topic(access.next_value()?),
            "DataWord" => FieldLocation::DataWord(access.next_value()?),
            "DataOffset" => FieldLocation::DataOffset(access.next_value()?),
            "Data" => {
                let _: Option<()> = access.next_value()?;
                FieldLocation::Data
            }
            other => {
                return Err(serde::de::Error::custom(format!(
                    "unknown field location variant {other:?}"
                )));
            }
        };
        if access.next_key::<String>()?.is_some() {
            return Err(serde::de::Error::custom(
                "field location map must contain exactly one variant",
            ));
        }
        Ok(location)
    }
}

#[must_use]
pub fn default_authoritative_source() -> RegistrySourceKind {
    RegistrySourceKind::Authoritative
}

#[must_use]
pub fn default_curated_source() -> RegistrySourceKind {
    RegistrySourceKind::Curated
}

#[must_use]
pub fn default_high_confidence() -> RegistryConfidence {
    RegistryConfidence::High
}

#[must_use]
pub fn default_medium_confidence() -> RegistryConfidence {
    RegistryConfidence::Medium
}

#[must_use]
pub fn default_low_confidence() -> RegistryConfidence {
    RegistryConfidence::Low
}

pub(crate) mod serde_address {
    use alloy_primitives::Address;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(address: &Address, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&address.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Address, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        parse_address(&value).map_err(serde::de::Error::custom)
    }

    pub(crate) fn parse_address(value: &str) -> Result<Address, String> {
        let hex = value.strip_prefix("0x").unwrap_or(value);
        let normalized = if hex.len() % 2 == 0 {
            hex.to_string()
        } else {
            format!("0{hex}")
        };
        let bytes = hex::decode(normalized).map_err(|err| err.to_string())?;
        if bytes.len() > 20 {
            return Err(format!(
                "Address must be at most 20 bytes, got {}",
                bytes.len()
            ));
        }
        let mut padded = [0u8; 20];
        let start = 20 - bytes.len();
        padded[start..].copy_from_slice(&bytes);
        Ok(Address::from(padded))
    }
}

pub(crate) mod serde_option_address {
    use alloy_primitives::Address;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(address: &Option<Address>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match address {
            Some(address) => serializer.serialize_some(&address.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Address>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Option::<String>::deserialize(deserializer)?;
        value
            .map(|value| {
                super::serde_address::parse_address(&value).map_err(serde::de::Error::custom)
            })
            .transpose()
    }
}

pub(crate) mod serde_b256 {
    use alloy_primitives::B256;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(value: &B256, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<B256, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        parse_b256(&value).map_err(serde::de::Error::custom)
    }

    pub(crate) fn parse_b256(value: &str) -> Result<B256, String> {
        let hex = value.strip_prefix("0x").unwrap_or(value);
        let normalized = if hex.len() % 2 == 0 {
            hex.to_string()
        } else {
            format!("0{hex}")
        };
        let bytes = hex::decode(normalized).map_err(|err| err.to_string())?;
        if bytes.len() > 32 {
            return Err(format!(
                "B256 must be at most 32 bytes, got {}",
                bytes.len()
            ));
        }
        let mut padded = [0u8; 32];
        let start = 32 - bytes.len();
        padded[start..].copy_from_slice(&bytes);
        let bytes = padded;
        Ok(B256::from(bytes))
    }
}

pub(crate) mod serde_option_b256 {
    use alloy_primitives::B256;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(value: &Option<B256>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(value) => serializer.serialize_some(&value.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<B256>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Option::<String>::deserialize(deserializer)?;
        value
            .map(|value| super::serde_b256::parse_b256(&value).map_err(serde::de::Error::custom))
            .transpose()
    }
}

pub(crate) mod serde_b256_vec {
    use alloy_primitives::B256;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(values: &[B256], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let strings: Vec<String> = values.iter().map(ToString::to_string).collect();
        strings.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<B256>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Vec::<String>::deserialize(deserializer)?
            .into_iter()
            .map(|value| super::serde_b256::parse_b256(&value).map_err(serde::de::Error::custom))
            .collect()
    }
}

pub(crate) mod serde_selector {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(selector: &[u8; 4], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&format!("0x{}", hex::encode(selector)))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<[u8; 4], D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        let hex = value.strip_prefix("0x").unwrap_or(&value);
        let bytes = hex::decode(hex).map_err(serde::de::Error::custom)?;
        bytes.try_into().map_err(|bytes: Vec<u8>| {
            serde::de::Error::custom(format!("selector must be 4 bytes, got {}", bytes.len()))
        })
    }
}
