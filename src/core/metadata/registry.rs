use crate::core::types::{Address, Asset, AssetId, AssetKind};
use ahash::{AHashMap, AHashSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressRole {
    Wallet,
    DexRouter,
    LendingProtocol,
    Vault,
    NftMarketplace,
    Bridge,
    MevBot,
    AccountAbstractionEntryPoint,
    Contract,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetMetadata {
    pub symbol: String,
    pub name: Option<String>,
    pub decimals: u8,
    pub kind: AssetKind,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainConfig {
    pub chain_id: u64,
    pub name: String,
    pub native_symbol: String,
    pub zero_address: Address,
    #[serde(default)]
    pub coinbase_addresses: Vec<Address>,
    #[serde(default)]
    pub erc4337_entrypoints: Vec<Address>,
}

impl ChainConfig {
    pub fn ethereum() -> Self {
        Self {
            chain_id: 1,
            name: "Ethereum".to_string(),
            native_symbol: "ETH".to_string(),
            zero_address: Address::ZERO,
            coinbase_addresses: vec![],
            erc4337_entrypoints: vec![],
        }
    }

    pub fn polygon() -> Self {
        Self {
            chain_id: 137,
            name: "Polygon".to_string(),
            native_symbol: "MATIC".to_string(),
            zero_address: Address::ZERO,
            coinbase_addresses: vec![],
            erc4337_entrypoints: vec![],
        }
    }

    pub fn arbitrum() -> Self {
        Self {
            chain_id: 42161,
            name: "Arbitrum One".to_string(),
            native_symbol: "ETH".to_string(),
            zero_address: Address::ZERO,
            coinbase_addresses: vec![],
            erc4337_entrypoints: vec![],
        }
    }
}

pub struct MetadataRegistry {
    chain_config: ChainConfig,
    assets_by_address: AHashMap<Address, AssetMetadata>,
    assets_by_symbol: AHashMap<String, Vec<Address>>,
    address_roles: AHashMap<Address, AddressRole>,
    coinbase_addresses: AHashSet<Address>,
    erc4337_entrypoints: AHashSet<Address>,
}

impl MetadataRegistry {
    pub fn new(chain_config: ChainConfig) -> Self {
        let coinbase_addresses = chain_config.coinbase_addresses.iter().copied().collect();
        let erc4337_entrypoints = chain_config.erc4337_entrypoints.iter().copied().collect();
        Self {
            chain_config,
            assets_by_address: AHashMap::new(),
            assets_by_symbol: AHashMap::new(),
            address_roles: AHashMap::new(),
            coinbase_addresses,
            erc4337_entrypoints,
        }
    }

    pub fn chain_config(&self) -> &ChainConfig {
        &self.chain_config
    }

    pub fn zero_address(&self) -> Address {
        self.chain_config.zero_address
    }

    pub fn add_asset(&mut self, address: Address, metadata: AssetMetadata) {
        self.assets_by_symbol
            .entry(metadata.symbol.clone())
            .or_default()
            .push(address);
        self.assets_by_address.insert(address, metadata);
    }

    pub fn get_asset(&self, address: &Address) -> Option<&AssetMetadata> {
        self.assets_by_address.get(address)
    }

    pub fn find_by_symbol(&self, symbol: &str) -> Vec<&AssetMetadata> {
        self.assets_by_symbol
            .get(symbol)
            .map(|addrs| {
                addrs
                    .iter()
                    .filter_map(|a| self.assets_by_address.get(a))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn enrich_asset(&self, mut asset: Asset) -> Asset {
        if let Some(contract) = asset.id.contract() {
            if let Some(m) = self.get_asset(contract) {
                asset.symbol = m.symbol.clone();
                asset.decimals = m.decimals;
                asset.kind = m.kind;
                asset.name = m.name.clone();
            }
        }
        asset
    }

    pub fn get_asset_kind(&self, asset_id: &AssetId) -> AssetKind {
        match asset_id.contract() {
            Some(contract) => self.get_asset(contract).map(|m| m.kind).unwrap_or_else(|| {
                match asset_id {
                    AssetId::Erc20 { .. } => AssetKind::Fungible,
                    AssetId::Erc721 { .. } | AssetId::Erc1155 { .. } => AssetKind::Nft,
                    _ => AssetKind::Unknown,
                }
            }),
            None => AssetKind::Fungible,
        }
    }

    pub fn set_role(&mut self, address: Address, role: AddressRole) {
        self.address_roles.insert(address, role);
    }

    pub fn get_role(&self, address: &Address) -> AddressRole {
        self.address_roles
            .get(address)
            .copied()
            .unwrap_or(AddressRole::Wallet)
    }

    pub fn is_coinbase(&self, address: &Address) -> bool {
        self.coinbase_addresses.contains(address)
    }

    pub fn is_erc4337_entrypoint(&self, address: &Address) -> bool {
        self.erc4337_entrypoints.contains(address)
    }

    pub fn known_contracts(&self) -> Vec<Address> {
        self.assets_by_address.keys().copied().collect()
    }

    pub fn stats(&self) -> RegistryStats {
        RegistryStats {
            total_assets: self.assets_by_address.len(),
            total_roles: self.address_roles.len(),
            verified_assets: self.assets_by_address.values().filter(|m| m.verified).count(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RegistryStats {
    pub total_assets: usize,
    pub total_roles: usize,
    pub verified_assets: usize,
}
