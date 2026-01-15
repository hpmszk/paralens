use crate::core::error::{MetadataError, Result};
use crate::core::metadata::registry::{
    AddressRole, AssetMetadata, ChainConfig, MetadataRegistry,
};
use crate::core::types::{Address, AssetKind};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct MetadataConfig {
    #[serde(default)]
    chain: Option<ChainConfigData>,
    #[serde(default)]
    assets: Vec<AssetConfig>,
    #[serde(default)]
    addresses: Vec<AddressConfig>,
}

#[derive(Debug, Deserialize)]
struct ChainConfigData {
    chain_id: u64,
    name: String,
    native_symbol: String,
    #[serde(default)]
    coinbase_addresses: Vec<String>,
    #[serde(default)]
    erc4337_entrypoints: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AssetConfig {
    address: String,
    symbol: String,
    #[serde(default)]
    name: Option<String>,
    decimals: u8,
    kind: AssetKind,
    #[serde(default = "default_verified")]
    verified: bool,
}

fn default_verified() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct AddressConfig {
    address: String,
    role: AddressRole,
}

pub struct MetadataLoader;

impl MetadataLoader {
    pub fn from_json_file(path: impl AsRef<Path>) -> Result<MetadataRegistry> {
        let content = std::fs::read_to_string(path)?;
        Self::from_json_str(&content)
    }

    pub fn from_json_str(json: &str) -> Result<MetadataRegistry> {
        let config: MetadataConfig = serde_json::from_str(json)?;
        Self::build_registry(config)
    }

    pub fn from_toml_file(path: impl AsRef<Path>) -> Result<MetadataRegistry> {
        let content = std::fs::read_to_string(path)?;
        Self::from_toml_str(&content)
    }

    pub fn from_toml_str(toml_str: &str) -> Result<MetadataRegistry> {
        let config: MetadataConfig = toml::from_str(toml_str)?;
        Self::build_registry(config)
    }

    fn build_registry(config: MetadataConfig) -> Result<MetadataRegistry> {
        let chain_config = if let Some(c) = config.chain {
            let parse_addrs = |v: Vec<String>| -> Result<Vec<Address>> {
                v.into_iter()
                    .map(|s| {
                        s.parse().map_err(|e: crate::core::error::AddressError| {
                            MetadataError::InvalidConfig(e.to_string())
                        })
                    })
                    .collect::<std::result::Result<Vec<_>, MetadataError>>()
                    .map_err(crate::core::error::Error::from)
            };
            ChainConfig {
                chain_id: c.chain_id,
                name: c.name,
                native_symbol: c.native_symbol,
                zero_address: Address::ZERO,
                coinbase_addresses: parse_addrs(c.coinbase_addresses)?,
                erc4337_entrypoints: parse_addrs(c.erc4337_entrypoints)?,
            }
        } else {
            ChainConfig::ethereum()
        };

        let mut registry = MetadataRegistry::new(chain_config);

        for a in config.assets {
            let addr: Address = a
                .address
                .parse()
                .map_err(|e| MetadataError::InvalidConfig(format!("asset address: {}", e)))?;
            registry.add_asset(
                addr,
                AssetMetadata {
                    symbol: a.symbol,
                    name: a.name,
                    decimals: a.decimals,
                    kind: a.kind,
                    verified: a.verified,
                },
            );
        }

        for a in config.addresses {
            let addr: Address = a
                .address
                .parse()
                .map_err(|e| MetadataError::InvalidConfig(format!("address: {}", e)))?;
            registry.set_role(addr, a.role);
        }

        Ok(registry)
    }

    /// Default Ethereum mainnet registry with common tokens and roles.
    pub fn ethereum_mainnet() -> MetadataRegistry {
        let json = r#"
{
    "chain": { "chain_id": 1, "name": "Ethereum", "native_symbol": "ETH" },
    "assets": [
        { "address": "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48", "symbol": "USDC", "name": "USD Coin", "decimals": 6, "kind": "fungible" },
        { "address": "0xdAC17F958D2ee523a2206206994597C13D831ec7", "symbol": "USDT", "name": "Tether USD", "decimals": 6, "kind": "fungible" },
        { "address": "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2", "symbol": "WETH", "name": "Wrapped Ether", "decimals": 18, "kind": "wrapped" }
    ],
    "addresses": [
        { "address": "0x7d2768dE32b0b80b7a3454c06BdAc94A69DDc7A9", "role": "lending_protocol" },
        { "address": "0x7a250d5630B4cF539739dF2C5dAcb4c659F2488D", "role": "dex_router" }
    ]
}
"#;
        Self::from_json_str(json).expect("ethereum_mainnet default JSON")
    }
}
