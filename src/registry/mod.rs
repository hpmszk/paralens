//! Protocol registry types and interfaces.
//!
//! JSON-backed, registry-only enrichment. Registry lookups never affect L0–L6
//! value-flow or semantic classification and are safe to disable entirely.

use alloy_primitives::Address;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Stable identifier for a protocol entity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProtocolId(pub String);

/// High-level category for a protocol, mirroring the roadmap spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    CexWallet,
    Unknown,
}

impl ProtocolCategory {
    fn from_str(s: &str) -> Self {
        match s {
            "DexRouter" => Self::DexRouter,
            "Aggregator" => Self::Aggregator,
            "Bridge" => Self::Bridge,
            "Lending" => Self::Lending,
            "LST" => Self::Lst,
            "Vault" => Self::Vault,
            "Perps" => Self::Perps,
            "NftMarketplace" => Self::NftMarketplace,
            "Infra" => Self::Infra,
            "CexWallet" => Self::CexWallet,
            _ => Self::Unknown,
        }
    }

    /// Human-readable label for API output.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DexRouter => "DexRouter",
            Self::Aggregator => "Aggregator",
            Self::Bridge => "Bridge",
            Self::Lending => "Lending",
            Self::Lst => "LST",
            Self::Vault => "Vault",
            Self::Perps => "Perps",
            Self::NftMarketplace => "NftMarketplace",
            Self::Infra => "Infra",
            Self::CexWallet => "CexWallet",
            Self::Unknown => "Unknown",
        }
    }
}

/// Lightweight view returned from lookups, decoupled from storage details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolInfo {
    pub id: ProtocolId,
    pub name: String,
    pub category: ProtocolCategory,
    /// Per-contract label from the registry (e.g. "Uniswap V3: Router 2").
    pub contract_label: Option<String>,
}

/// Interface for any registry implementation.
pub trait ProtocolRegistry: Send + Sync {
    fn lookup_protocol(&self, contract: &Address) -> Option<ProtocolInfo>;

    fn registry_version(&self) -> String {
        "unknown".to_string()
    }

    fn registry_hash(&self) -> [u8; 32] {
        [0u8; 32]
    }

    fn registry_address_count(&self) -> usize {
        0
    }
}

// ---------- JSON-backed implementation ----------

#[derive(Deserialize)]
struct JsonProtocol {
    id: String,
    name: String,
    category: String,
    #[serde(default)]
    contracts: Vec<String>,
    #[serde(default)]
    labels: HashMap<String, String>,
}

#[derive(Deserialize)]
struct JsonRegistry {
    #[serde(default)]
    version: Option<String>,
    protocols: Vec<JsonProtocol>,
}

#[derive(Deserialize)]
struct CsvLabelRecord {
    address: String,
    #[serde(rename = "chainId")]
    chain_id: Option<u64>,
    label: String,
    #[serde(rename = "nameTag")]
    name_tag: Option<String>,
}

/// In-memory registry loaded from a JSON file.
#[derive(Clone, Debug, Default)]
pub struct JsonProtocolRegistry {
    by_address: HashMap<Address, ProtocolInfo>,
    version: String,
    hash: [u8; 32],
}

/// Summary statistics for validation / logging.
pub struct RegistryStats {
    pub protocol_count: usize,
    pub address_count: usize,
    pub category_counts: HashMap<ProtocolCategory, usize>,
}

impl JsonProtocolRegistry {
    fn category_priority(category: ProtocolCategory) -> usize {
        match category {
            ProtocolCategory::CexWallet => 0,
            ProtocolCategory::Bridge => 1,
            ProtocolCategory::NftMarketplace => 2,
            ProtocolCategory::Perps => 3,
            ProtocolCategory::Lending => 4,
            ProtocolCategory::Vault => 5,
            ProtocolCategory::Lst => 6,
            ProtocolCategory::Aggregator => 7,
            ProtocolCategory::DexRouter => 8,
            ProtocolCategory::Infra => 9,
            ProtocolCategory::Unknown => 10,
        }
    }

    fn should_replace(existing: &ProtocolInfo, new: &ProtocolInfo) -> bool {
        let existing_rank = Self::category_priority(existing.category);
        let new_rank = Self::category_priority(new.category);
        if new_rank < existing_rank {
            return true;
        }
        if new_rank > existing_rank {
            return false;
        }
        // Tie-breaker keeps behavior deterministic irrespective of HashMap insertion order.
        new.id.0 < existing.id.0
    }

    fn compute_hash_for_map(by_address: &HashMap<Address, ProtocolInfo>) -> [u8; 32] {
        let mut items: Vec<(&Address, &ProtocolInfo)> = by_address.iter().collect();
        items.sort_by_key(|(addr, _)| addr.0);

        let mut bytes = Vec::new();
        for (addr, info) in items {
            bytes.extend_from_slice(addr.as_slice());
            bytes.push(0x1f);
            bytes.extend_from_slice(info.category.as_str().as_bytes());
            bytes.push(0x1f);
            bytes.extend_from_slice(info.name.as_bytes());
            bytes.push(0x1e);
        }

        crate::engine::keccak256(&bytes)
    }

    fn normalize_protocol_key(input: &str) -> String {
        input
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect()
    }

    fn add_protocol_info(
        by_address: &mut HashMap<Address, ProtocolInfo>,
        addr_str: &str,
        info: ProtocolInfo,
    ) {
        if let Ok(addr) = addr_str.parse::<Address>() {
            match by_address.get(&addr) {
                Some(existing) if !Self::should_replace(existing, &info) => {}
                _ => {
                    by_address.insert(addr, info);
                }
            }
        }
    }

    fn merge_csv_labels<L: AsRef<Path>>(
        labels_csv_path: L,
        by_address: &mut HashMap<Address, ProtocolInfo>,
        protocol_aliases: &HashMap<String, (ProtocolId, String, ProtocolCategory)>,
    ) -> Result<(), String> {
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_path(labels_csv_path.as_ref())
            .map_err(|e| format!("failed to open labels.csv fallback: {e}"))?;
        for row in reader.deserialize::<CsvLabelRecord>() {
            let record = row.map_err(|e| format!("invalid labels.csv row: {e}"))?;
            // Registry currently models Ethereum protocol identities.
            if record.chain_id.unwrap_or(1) != 1 {
                continue;
            }

            let normalized_key = Self::normalize_protocol_key(&record.label);
            let (id, name, category) = protocol_aliases
                .get(&normalized_key)
                .cloned()
                .unwrap_or_else(|| {
                    let inferred_name = if record.label.trim().is_empty() {
                        "Unknown".to_string()
                    } else {
                        record.label.clone()
                    };
                    (
                        ProtocolId(format!("csv_{}", normalized_key)),
                        inferred_name,
                        ProtocolCategory::Unknown,
                    )
                });

            let info = ProtocolInfo {
                id,
                name,
                category,
                contract_label: record.name_tag.clone(),
            };
            Self::add_protocol_info(by_address, &record.address, info);
        }
        Ok(())
    }

    fn from_parsed_registry<R: AsRef<Path>, L: AsRef<Path>>(
        parsed: JsonRegistry,
        labels_csv_path: Option<L>,
        _registry_path: R,
    ) -> Result<Self, String> {
        let mut by_address = HashMap::new();
        let mut protocol_aliases: HashMap<String, (ProtocolId, String, ProtocolCategory)> =
            HashMap::new();
        for p in &parsed.protocols {
            let category = ProtocolCategory::from_str(&p.category);
            let id = ProtocolId(p.id.clone());

            // Build reverse label map: address_hex -> label_text.
            let mut addr_to_label: HashMap<String, String> = HashMap::new();
            for (label_text, addr_hex) in &p.labels {
                addr_to_label.insert(addr_hex.to_lowercase(), label_text.clone());
            }

            let alias_value = (id.clone(), p.name.clone(), category);
            protocol_aliases
                .entry(Self::normalize_protocol_key(&p.id))
                .or_insert_with(|| alias_value.clone());
            protocol_aliases
                .entry(Self::normalize_protocol_key(&p.name))
                .or_insert(alias_value);

            for addr_str in &p.contracts {
                let contract_label = addr_to_label.get(&addr_str.to_lowercase()).cloned();
                let info = ProtocolInfo {
                    id: id.clone(),
                    name: p.name.clone(),
                    category,
                    contract_label,
                };
                Self::add_protocol_info(&mut by_address, addr_str, info);
            }

            // Also ingest addresses that appear only in labels map and are missing from contracts.
            for (label_text, addr_str) in &p.labels {
                let info = ProtocolInfo {
                    id: id.clone(),
                    name: p.name.clone(),
                    category,
                    contract_label: Some(label_text.clone()),
                };
                Self::add_protocol_info(&mut by_address, addr_str, info);
            }
        }

        if let Some(labels_path) = labels_csv_path {
            Self::merge_csv_labels(labels_path, &mut by_address, &protocol_aliases)?;
        }

        let hash = Self::compute_hash_for_map(&by_address);
        Ok(JsonProtocolRegistry {
            by_address,
            version: parsed.version.unwrap_or_else(|| "unknown".to_string()),
            hash,
        })
    }

    /// Load registry from a JSON file at the given path.
    pub fn load_from_path<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let data = fs::read_to_string(path.as_ref())
            .map_err(|e| format!("failed to read protocol registry: {e}"))?;
        let parsed: JsonRegistry =
            serde_json::from_str(&data).map_err(|e| format!("invalid registry JSON: {e}"))?;
        Self::from_parsed_registry(parsed, Option::<&Path>::None, path)
    }

    /// Load registry from JSON and optionally merge supplemental address labels from CSV.
    pub fn load_from_path_with_labels<R: AsRef<Path>, L: AsRef<Path>>(
        registry_path: R,
        labels_csv_path: Option<L>,
    ) -> Result<Self, String> {
        let data = fs::read_to_string(registry_path.as_ref())
            .map_err(|e| format!("failed to read protocol registry: {e}"))?;
        let parsed: JsonRegistry =
            serde_json::from_str(&data).map_err(|e| format!("invalid registry JSON: {e}"))?;
        Self::from_parsed_registry(parsed, labels_csv_path, registry_path)
    }

    pub fn stats(&self) -> RegistryStats {
        let mut category_counts: HashMap<ProtocolCategory, usize> = HashMap::new();
        let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for info in self.by_address.values() {
            *category_counts.entry(info.category).or_insert(0) += 1;
            seen_ids.insert(info.id.0.clone());
        }
        RegistryStats {
            protocol_count: seen_ids.len(),
            address_count: self.by_address.len(),
            category_counts,
        }
    }

    pub fn address_count(&self) -> usize {
        self.by_address.len()
    }

    pub fn compute_hash(&self) -> [u8; 32] {
        self.hash
    }

    pub fn version(&self) -> String {
        self.version.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_test_path(name: &str, ext: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("paralens_{name}_{nanos}.{ext}"))
    }

    #[test]
    fn load_from_path_includes_json_label_only_addresses() {
        let registry_path = unique_test_path("registry_labels_only", "json");
        let json = r#"{
  "version": "test",
  "protocols": [
    {
      "id": "oneinch",
      "name": "1inch Network",
      "category": "Aggregator",
      "contracts": [],
      "labels": {
        "1inch: Aggregation Executor 5": "0x990636ecb3ff04d33d92e970d3d588bf5cd8d086"
      }
    }
  ]
}"#;
        fs::write(&registry_path, json).unwrap();

        let registry = JsonProtocolRegistry::load_from_path(&registry_path).unwrap();
        let addr: Address = "0x990636ecb3ff04d33d92e970d3d588bf5cd8d086"
            .parse()
            .unwrap();
        let info = registry.lookup_protocol(&addr).expect("address should exist");
        assert_eq!(info.name, "1inch Network");
        assert_eq!(info.category, ProtocolCategory::Aggregator);

        let _ = fs::remove_file(registry_path);
    }

    #[test]
    fn load_from_path_with_labels_merges_missing_addresses() {
        let registry_path = unique_test_path("registry_base", "json");
        let labels_path = unique_test_path("labels_fallback", "csv");
        let json = r#"{
  "version": "test",
  "protocols": [
    {
      "id": "1inch",
      "name": "1inch Network",
      "category": "Aggregator",
      "contracts": ["0x111111125421ca6dc452d289314280a0f8842a65"],
      "labels": {}
    }
  ]
}"#;
        let csv = "address,chainId,label,nameTag\n\"0x990636ecb3ff04d33d92e970d3d588bf5cd8d086\",1,\"1inch\",\"1inch: Aggregation Executor 5\"\n";
        fs::write(&registry_path, json).unwrap();
        fs::write(&labels_path, csv).unwrap();

        let registry =
            JsonProtocolRegistry::load_from_path_with_labels(&registry_path, Some(&labels_path))
                .unwrap();
        let addr: Address = "0x990636ecb3ff04d33d92e970d3d588bf5cd8d086"
            .parse()
            .unwrap();
        let info = registry.lookup_protocol(&addr).expect("csv address should exist");
        assert_eq!(info.name, "1inch Network");
        assert_eq!(info.category, ProtocolCategory::Aggregator);
        assert_eq!(
            info.contract_label.as_deref(),
            Some("1inch: Aggregation Executor 5")
        );

        let _ = fs::remove_file(registry_path);
        let _ = fs::remove_file(labels_path);
    }
}

impl ProtocolRegistry for JsonProtocolRegistry {
    fn lookup_protocol(&self, contract: &Address) -> Option<ProtocolInfo> {
        self.by_address.get(contract).cloned()
    }

    fn registry_version(&self) -> String {
        self.version()
    }

    fn registry_hash(&self) -> [u8; 32] {
        self.compute_hash()
    }

    fn registry_address_count(&self) -> usize {
        self.address_count()
    }
}
