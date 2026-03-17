//! Protocol registry types and interfaces.
//!
//! JSON-backed, registry-only enrichment used at L5–L6. Registry lookups
//! never affect L0–L4 value-flow and are safe to disable.

use alloy_primitives::Address;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Stable identifier for a protocol entity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProtocolId(pub String);

/// High-level category for a protocol, mirroring the roadmap spec.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProtocolCategory {
    DexRouter,
    Aggregator,
    Bridge,
    Lending,
    Lst,
    Vault,
    Perps,
    NftMarketplace,
    Infra,
    Unknown,
}

impl ProtocolCategory {
    fn from_str(s: &str) -> Self {
        match s {
            "DexRouter" => ProtocolCategory::DexRouter,
            "Aggregator" => ProtocolCategory::Aggregator,
            "Bridge" => ProtocolCategory::Bridge,
            "Lending" => ProtocolCategory::Lending,
            "LST" => ProtocolCategory::Lst,
            "Vault" => ProtocolCategory::Vault,
            "Perps" => ProtocolCategory::Perps,
            "NftMarketplace" => ProtocolCategory::NftMarketplace,
            "Infra" => ProtocolCategory::Infra,
            _ => ProtocolCategory::Unknown,
        }
    }
}

/// A protocol with a set of on-chain contracts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Protocol {
    pub id: ProtocolId,
    pub name: String,
    pub category: ProtocolCategory,
    pub contracts: Vec<Address>,
}

/// Lightweight view returned from lookups, decoupled from storage details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolInfo {
    pub id: ProtocolId,
    pub name: String,
    pub category: ProtocolCategory,
}

/// Interface for any registry implementation.
pub trait ProtocolRegistry {
    /// Returns protocol information for a contract address, if present.
    fn lookup_protocol(&self, contract: &Address) -> Option<ProtocolInfo>;
}

// ---------- JSON-backed implementation ----------

#[derive(Deserialize)]
struct JsonProtocol {
    id: String,
    name: String,
    category: String,
    #[serde(default)]
    contracts: Vec<String>,
}

#[derive(Deserialize)]
struct JsonRegistry {
    protocols: Vec<JsonProtocol>,
}

/// In-memory registry loaded from a JSON file.
#[derive(Clone, Debug, Default)]
pub struct JsonProtocolRegistry {
    by_address: HashMap<Address, ProtocolInfo>,
}

impl JsonProtocolRegistry {
    /// Load registry from a JSON file at the given path.
    pub fn load_from_path<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let data = fs::read_to_string(path.as_ref())
            .map_err(|e| format!("failed to read protocol registry: {e}"))?;
        let parsed: JsonRegistry =
            serde_json::from_str(&data).map_err(|e| format!("invalid registry JSON: {e}"))?;

        let mut by_address = HashMap::new();
        for p in parsed.protocols {
            let category = ProtocolCategory::from_str(&p.category);
            let id = ProtocolId(p.id.clone());
            let info = ProtocolInfo {
                id,
                name: p.name.clone(),
                category,
            };
            for addr_str in p.contracts {
                if let Ok(addr) = addr_str.parse::<Address>() {
                    by_address.insert(addr, info.clone());
                }
            }
        }

        Ok(JsonProtocolRegistry { by_address })
    }
}

impl ProtocolRegistry for JsonProtocolRegistry {
    fn lookup_protocol(&self, contract: &Address) -> Option<ProtocolInfo> {
        self.by_address.get(contract).cloned()
    }
}


