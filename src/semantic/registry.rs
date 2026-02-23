//! Address registry: load canonical CSV (address, name_tag, category) and optional
//! inference from legacy name-tag-only exports.

use std::collections::HashMap;
use std::path::Path;

use alloy_primitives::Address;
use csv::ReaderBuilder;
use hex::FromHex;

use super::types::AddressCategory;

/// In-memory registry: address → (name_tag, category). First row per address wins.
#[derive(Clone, Debug, Default)]
pub struct AddressRegistry {
    pub entries: HashMap<Address, (String, AddressCategory)>,
}

impl AddressRegistry {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Load from canonical CSV: address, name_tag, category. Skips header and invalid rows.
    pub fn load_from_path(path: &Path) -> Result<Self, csv::Error> {
        let mut rdr = ReaderBuilder::new()
            .has_headers(true)
            .trim(csv::Trim::All)
            .from_path(path)?;
        let mut entries = HashMap::new();
        for result in rdr.records() {
            let record = result?;
            if record.len() < 3 {
                continue;
            }
            let addr_str = record.get(0).unwrap_or("").trim();
            let name_tag = record.get(1).unwrap_or("").to_string();
            let category_str = record.get(2).unwrap_or("").trim();
            let Ok(bytes) = <[u8; 20]>::from_hex(addr_str.trim_start_matches("0x")) else {
                continue;
            };
            let addr = Address::from_slice(&bytes);
            let category = AddressCategory::from_registry_str(category_str);
            entries.entry(addr).or_insert((name_tag, category));
        }
        Ok(Self { entries })
    }

    /// Lookup category; if not in registry, infer from name_tag when provided, else Unknown.
    pub fn category_or_infer(&self, address: Address, name_tag: Option<&str>) -> AddressCategory {
        if let Some((_, cat)) = self.entries.get(&address) {
            return *cat;
        }
        name_tag
            .map(infer_category_from_name_tag)
            .unwrap_or(AddressCategory::Unknown)
    }

    pub fn category(&self, address: Address) -> AddressCategory {
        self.entries
            .get(&address)
            .map(|(_, c)| *c)
            .unwrap_or(AddressCategory::Unknown)
    }
}

/// Deterministic inference from legacy "Name Tag" when registry has no category.
/// Used when loading old export CSVs (Address, Name Tag, Balance, …) without a category column.
pub fn infer_category_from_name_tag(name_tag: &str) -> AddressCategory {
    let t = name_tag.trim();
    if t.is_empty() {
        return AddressCategory::Unknown;
    }
    let lower = t.to_lowercase();
    if lower.contains("bridge") || lower.contains("portal") || lower.contains("ether bridge") {
        return AddressCategory::BridgeContract;
    }
    if lower.contains("liquidity pool") || lower.contains("dex") {
        return AddressCategory::DexPool;
    }
    if lower.contains("multisig") {
        return AddressCategory::Multisig;
    }
    if lower.contains("deposit contract") || lower.contains("staking") {
        return AddressCategory::StakingContract;
    }
    if lower.contains("wrapped ") || lower.contains("peg tokens") || lower.contains("binance-peg") {
        return AddressCategory::TokenContract;
    }
    if lower.contains("custody") || lower.contains("custodian") {
        return AddressCategory::Custodian;
    }
    if lower.contains("withdrawdao") || lower.contains("governance") {
        return AddressCategory::Governance;
    }
    if lower.contains("tornado") || lower.contains("lockbox") {
        return AddressCategory::Infrastructure;
    }
    let exchange_like = [
        "binance", "kraken", "okx", "coinbase", "bitfinex", "robinhood", "upbit",
        "bithumb", "gemini", "paxos", "crypto.com", "bitget", "bitbank", "gate",
        "revolut", "quadriga", "deribit", "ceffu",
    ];
    if exchange_like.iter().any(|s| lower.contains(s)) {
        return AddressCategory::Exchange;
    }
    AddressCategory::Unknown
}
