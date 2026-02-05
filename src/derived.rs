//! Per-transaction derived state for CBC classification.
//!
//! Computes A(tx), Δ(address, asset), SupplyΔ(asset), and trace flags from
//! raw transaction, logs, and traces. ETH movement includes both tx.value and
//! trace-level value (internal calls, refunds, etc.). Only ERC20 Transfer logs
//! are parsed; ERC721/ERC1155 are excluded to avoid conflating with fungible logic.

use hypersync_client::format::{Address, Quantity};
use hypersync_client::simple_types::{Log, Trace, Transaction};
use std::collections::{HashMap, HashSet};

/// ERC20 Transfer topic0 (keccak256("Transfer(address,address,uint256)")).
pub const ERC20_TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d,
    0xaa, 0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23,
    0xb3, 0xef,
];

/// Sentinel address for native ETH (zero address used as asset key).
fn eth_asset_key() -> [u8; 20] {
    [0u8; 20]
}

/// Asset identifier: native ETH or ERC20 token contract address.
/// ERC721/ERC1155 are excluded from parsing (see compute_derived) to avoid
/// conflating NFT transfers with fungible amounts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Asset {
    Native,
    /// ERC20 token by contract address.
    Token(Address),
}

impl Asset {
    /// 20-byte key for this asset (zero for Native, token address for Token).
    pub fn as_key(&self) -> [u8; 20] {
        match self {
            Asset::Native => eth_asset_key(),
            Asset::Token(addr) => {
                let slice = addr.as_ref();
                let mut key = [0u8; 20];
                key.copy_from_slice(slice);
                key
            }
        }
    }
}

/// Per-transaction derived data used by the CBC classifier.
#[derive(Debug, Default, Clone)]
pub struct TxDerived {
    /// Set of assets touched in this tx (ETH + token contracts from Transfer logs).
    pub assets: HashSet<Asset>,
    /// Net balance delta per (address, asset). Sign: positive = received, negative = sent.
    pub deltas: HashMap<([u8; 20], [u8; 20]), i128>,
    /// Supply delta per token asset (positive = mint, negative = burn).
    pub supply_deltas: HashMap<[u8; 20], i128>,
    /// True if any trace has depth > 0 (trace_address.len() > 0).
    pub internal_calls_present: bool,
    /// Trace types seen in this tx (e.g. "call", "create", "create2", "suicide").
    pub trace_types: HashSet<String>,
    /// True if tx.to is None (contract creation).
    pub contract_creation: bool,
    /// Number of logs (for NO_OP check).
    pub log_count: usize,
    /// Number of traces (for NO_OP check; top-level only vs any).
    pub trace_count: usize,
    /// True if any trace has value > 0 (internal ETH movement). Used for BalancedAssetRotation.
    pub internal_value_traces: bool,
}

/// Parses Quantity to i128 (for ETH values). Caps at i128::MAX if larger.
fn quantity_to_i128(q: &Option<Quantity>) -> i128 {
    let b = match q.as_ref() {
        Some(q) => q.as_ref(),
        None => return 0,
    };
    if b.is_empty() {
        return 0;
    }
    if b.len() <= 16 {
        let mut arr = [0u8; 16];
        arr[16 - b.len()..].copy_from_slice(b);
        i128::from_be_bytes(arr)
    } else {
        // Cap to avoid overflow; > i128::MAX treated as i128::MAX
        i128::MAX
    }
}

/// Returns the 20-byte address from an Option<Address>, or zero if None.
fn address_to_key(opt: &Option<Address>) -> [u8; 20] {
    opt.as_ref()
        .map(|a| {
            let mut key = [0u8; 20];
            key.copy_from_slice(a.as_ref());
            key
        })
        .unwrap_or([0u8; 20])
}

/// Parses U256 amount from log data (first 32 bytes big-endian). Returns 0 if invalid.
fn parse_amount(data: &Option<hypersync_client::format::Data>) -> i128 {
    let data = match data {
        Some(d) => d.as_ref(),
        None => return 0,
    };
    if data.len() < 32 {
        return 0;
    }
    let mut bytes = [0u8; 16];
    let start = data.len().saturating_sub(16);
    bytes.copy_from_slice(&data[start..]);
    i128::from_be_bytes(bytes)
}

/// Extracts topic as 20-byte address (last 20 bytes of 32-byte topic).
fn topic_to_address(topic: &[u8]) -> [u8; 20] {
    if topic.len() < 20 {
        return [0u8; 20];
    }
    let mut key = [0u8; 20];
    key.copy_from_slice(&topic[topic.len() - 20..]);
    key
}

/// Builds TxDerived from one transaction and its logs and traces.
pub fn compute_derived(
    tx: &Transaction,
    logs: &[Log],
    traces: &[Trace],
) -> TxDerived {
    let from_key = address_to_key(&tx.from);
    let to_key_opt = tx.to.as_ref().map(|t| address_to_key(&Some(t.clone())));

    let mut assets = HashSet::new();
    let mut deltas: HashMap<([u8; 20], [u8; 20]), i128> = HashMap::new();
    let mut supply_deltas: HashMap<[u8; 20], i128> = HashMap::new();

    // Native ETH from tx.value (EOA -> tx.to)
    let value = quantity_to_i128(&tx.value);
    if value != 0 {
        assets.insert(Asset::Native);
        *deltas
            .entry((from_key, eth_asset_key()))
            .or_insert(0) -= value;
        if let Some(to) = to_key_opt {
            *deltas.entry((to, eth_asset_key())).or_insert(0) += value;
        }
    }

    // ETH from traces: only count refunds to sender. All other trace ETH is routing
    // noise (same ETH forwarded EOA→Router→Adapter→…); counting it would double-count.
    for trace in traces {
        let val = quantity_to_i128(&trace.value);
        if val <= 0 || trace.from.is_none() || trace.to.is_none() {
            continue;
        }
        let to_k = address_to_key(&trace.to);
        if to_k == from_key {
            assets.insert(Asset::Native);
            *deltas
                .entry((from_key, eth_asset_key()))
                .or_insert(0) += val;
        }
    }

    // ERC20 Transfer logs only. ERC721/ERC1155 use the same topic0 but have topic3 (tokenId);
    // we exclude those so we don't conflate NFT transfers with fungible amounts.
    for log in logs {
        let topics = &log.topics;
        let topic0 = topics.get(0).and_then(|t| t.as_ref());
        let topic0_bytes: &[u8] = topic0.map(|t| t.as_ref()).unwrap_or(&[]);
        if topic0_bytes != ERC20_TRANSFER_TOPIC0 {
            continue;
        }
        // ERC721 Transfer(address,address,uint256) has tokenId in topic3; exclude to avoid misclassification.
        if let Some(Some(t3)) = topics.get(3) {
            if t3.as_ref().iter().any(|&b| b != 0) {
                continue; // NFT Transfer, skip
            }
        }
        let token_key = address_to_key(&log.address);
        let from_log = topics
            .get(1)
            .and_then(|x| x.as_ref())
            .map(|t| topic_to_address(t.as_ref()))
            .unwrap_or([0u8; 20]);
        let to_log = topics
            .get(2)
            .and_then(|x| x.as_ref())
            .map(|t| topic_to_address(t.as_ref()))
            .unwrap_or([0u8; 20]);
        let amount = parse_amount(&log.data);

        if amount <= 0 {
            continue;
        }

        let mut arr = [0u8; 20];
        arr.copy_from_slice(&token_key);
        assets.insert(Asset::Token(Address::from(arr)));

        *deltas
            .entry((from_log, token_key))
            .or_insert(0) -= amount;
        *deltas.entry((to_log, token_key)).or_insert(0) += amount;

        // Supply: mint = from 0x0, burn = to 0x0
        let zero = [0u8; 20];
        if from_log == zero {
            *supply_deltas.entry(token_key).or_insert(0) += amount;
        }
        if to_log == zero {
            *supply_deltas.entry(token_key).or_insert(0) -= amount;
        }
    }

    let mut internal_calls_present = false;
    let mut trace_types = HashSet::new();
    for t in traces {
        if let Some(ref addr) = t.trace_address {
            if !addr.is_empty() {
                internal_calls_present = true;
            }
        }
        if let Some(ref ty) = t.type_ {
            trace_types.insert(ty.to_lowercase());
        }
    }

    let contract_creation = tx.to.is_none()
        || trace_types.contains("create")
        || trace_types.contains("create2");

    // Internal value movement = ETH moved internally without changing user balance.
    let user_eth = deltas.get(&(from_key, eth_asset_key())).copied().unwrap_or(0);
    let internal_value_traces = user_eth == 0 && traces.len() > 1;

    TxDerived {
        assets,
        deltas,
        supply_deltas,
        internal_calls_present,
        trace_types,
        contract_creation,
        log_count: logs.len(),
        trace_count: traces.len(),
        internal_value_traces,
    }
}

/// User delta for asset (tx.from perspective). Returns 0 if no entry.
pub fn user_delta(derived: &TxDerived, from_key: [u8; 20], asset: &Asset) -> i128 {
    let asset_key = asset.as_key();
    derived
        .deltas
        .get(&(from_key, asset_key))
        .copied()
        .unwrap_or(0)
}

/// All user (tx.from) deltas for this tx.
pub fn user_deltas_for_assets(
    derived: &TxDerived,
    from_key: [u8; 20],
) -> impl Iterator<Item = (Asset, i128)> + '_ {
    let from_key = from_key;
    derived.assets.iter().map(move |asset| {
        let delta = user_delta(derived, from_key, asset);
        (asset.clone(), delta)
    })
}

/// Supply delta for a token (by 20-byte contract address).
pub fn supply_delta(derived: &TxDerived, token_key: [u8; 20]) -> i128 {
    derived
        .supply_deltas
        .get(&token_key)
        .copied()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_eth_asset_key() {
        assert_eq!(eth_asset_key(), [0u8; 20]);
    }
}
