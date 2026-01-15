//! Address/asset metadata for classification (roles, kinds, config).
//! Structural kind lives on Asset (detected_standard); metadata provides overrides only.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::model::{Asset, AssetKind, Node};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum AddressRole {
    Wallet,
    Router,
    LendingProtocol,
    Vault,
    MevBuilder,
    AaEntryPoint,
    Forwarder,
    Other,
}

#[derive(Debug, Deserialize)]
struct MetadataConfig {
    zero_address: String,
    #[serde(default)]
    coinbase_addresses: Vec<String>,
    #[serde(default)]
    erc4337_entrypoints: Vec<String>,
    #[serde(default)]
    address_roles: HashMap<String, AddressRole>,
    #[serde(default)]
    assets: HashMap<String, AssetConfig>,
}

#[derive(Debug, Deserialize)]
struct AssetConfig {
    symbol: String,
    decimals: u8,
    kind: AssetKind,
}

#[derive(Debug, Clone)]
pub struct AssetMetadata {
    pub asset: Asset,
    pub kind: AssetKind,
}

#[derive(Debug, Clone)]
pub struct Metadata {
    pub zero_address: Node,
    pub coinbase_addresses: HashSet<Node>,
    pub erc4337_entrypoints: HashSet<Node>,
    pub address_roles: HashMap<Node, AddressRole>,
    pub assets_by_address: HashMap<String, AssetMetadata>,
}

impl Metadata {
    pub fn empty_with_zero(zero_address: &str) -> Self {
        Self {
            zero_address: Node {
                address: zero_address.to_string(),
            },
            coinbase_addresses: HashSet::new(),
            erc4337_entrypoints: HashSet::new(),
            address_roles: HashMap::new(),
            assets_by_address: HashMap::new(),
        }
    }

    pub fn from_json_str(s: &str) -> anyhow::Result<Self> {
        let cfg: MetadataConfig = serde_json::from_str(s)?;
        Ok(Self::from_config(cfg))
    }

    pub fn from_toml_str(s: &str) -> anyhow::Result<Self> {
        let cfg: MetadataConfig = toml::from_str(s)?;
        Ok(Self::from_config(cfg))
    }

    fn from_config(cfg: MetadataConfig) -> Self {
        let zero_address = Node {
            address: cfg.zero_address,
        };
        let coinbase_addresses = cfg
            .coinbase_addresses
            .into_iter()
            .map(|a| Node { address: a })
            .collect();
        let erc4337_entrypoints = cfg
            .erc4337_entrypoints
            .into_iter()
            .map(|a| Node { address: a })
            .collect();
        let address_roles = cfg
            .address_roles
            .into_iter()
            .map(|(addr, role)| (Node { address: addr }, role))
            .collect();
        let mut assets_by_address = HashMap::new();
        for (addr, ac) in cfg.assets {
            let asset = Asset {
                contract_address: Some(addr.clone()),
                symbol: ac.symbol,
                decimals: ac.decimals,
                detected_standard: ac.kind,
            };
            assets_by_address.insert(
                addr,
                AssetMetadata {
                    asset,
                    kind: ac.kind,
                },
            );
        }
        Self {
            zero_address,
            coinbase_addresses,
            erc4337_entrypoints,
            address_roles,
            assets_by_address,
        }
    }

    pub fn role_for(&self, address: &Node) -> Option<AddressRole> {
        self.address_roles.get(address).copied()
    }

    pub fn asset_for_contract(&self, contract_address: &str) -> Asset {
        self.assets_by_address
            .get(contract_address)
            .map(|m| m.asset.clone())
            .unwrap_or_else(|| Asset {
                contract_address: Some(contract_address.to_string()),
                symbol: "UNKNOWN".to_string(),
                decimals: 18,
                detected_standard: AssetKind::Other,
            })
    }

    /// Resolve kind: metadata override if present, else structural (asset.detected_standard).
    pub fn asset_kind(&self, asset: &Asset) -> AssetKind {
        asset
            .contract_address
            .as_ref()
            .and_then(|addr| self.assets_by_address.get(addr).map(|m| m.kind))
            .unwrap_or(asset.detected_standard)
    }
}
