//! Per-transaction derived state for CBC classification.
//!
//! Computes A(tx), Δ(address, asset), SupplyΔ(asset), and trace flags from
//! raw transaction, logs, and traces. ETH uses full per-address flow aggregation:
//! tx.value plus every trace's value (router→adapter→bridge, WETH, refunds, etc.).
//! ERC20 Transfer logs are parsed; ERC721/ERC1155 are excluded. WETH-style
//! `Deposit(address,uint256)` events are detected when the same contract received
//! ETH in a trace and emitted Deposit(dst=tx.from, wad); the user is then credited
//! with WrappedNative (so ETH→WETH classifies as MultiAssetExchange).

use hypersync_client::format::{Address, Quantity};
use hypersync_client::simple_types::{Log, Trace, Transaction};
use std::collections::{HashMap, HashSet};

/// ERC20 Transfer topic0 (keccak256("Transfer(address,address,uint256)")).
pub const ERC20_TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d,
    0xaa, 0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23,
    0xb3, 0xef,
];

/// WETH-style Deposit topic0 (keccak256("Deposit(address,uint256)")).
/// When the same contract receives ETH in a trace and emits this with dst=tx.from, we treat as user receiving WrappedNative.
const WETH_DEPOSIT_TOPIC0: [u8; 32] = [
    0xe1, 0xff, 0xfc, 0xc4, 0x92, 0x3d, 0x04, 0xb5, 0x59, 0xf4, 0xd2, 0x9a, 0x8b, 0xfc, 0x6c,
    0xda, 0x04, 0xeb, 0x5b, 0x0d, 0x3c, 0x46, 0x07, 0x51, 0xc2, 0x40, 0x2c, 0x5c, 0x5c, 0xc9,
    0x10, 0x9c,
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
    /// True if any trace type is suicide/selfdestruct (for SelfDestructExecution CBC).
    pub has_self_destruct: bool,
}

/// Max value that fits in i128 (2^127 - 1). Used for safe U256→i128 conversion.
const I128_MAX_U: u128 = i128::MAX as u128;

/// Parses big-endian bytes (up to 32 bytes) to i128. Caps at i128::MAX on overflow.
fn bytes_be_to_i128(b: &[u8]) -> i128 {
    if b.is_empty() {
        return 0;
    }
    let b = if b.len() > 32 { &b[b.len() - 32..] } else { b };
    // High bytes (all but last 16) must be zero for value to fit in u128
    let high_len = b.len().saturating_sub(16);
    if high_len > 0 && b[..high_len].iter().any(|&x| x != 0) {
        return i128::MAX;
    }
    let low = &b[b.len().saturating_sub(16)..];
    let mut arr = [0u8; 16];
    arr[16 - low.len()..].copy_from_slice(low);
    let u = u128::from_be_bytes(arr);
    if u > I128_MAX_U {
        i128::MAX
    } else {
        u as i128
    }
}

/// Parses Quantity to i128 (for ETH values). Uses full width; caps at i128::MAX if larger.
fn quantity_to_i128(q: &Option<Quantity>) -> i128 {
    let b = match q.as_ref() {
        Some(q) => q.as_ref(),
        None => return 0,
    };
    bytes_be_to_i128(b)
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

/// Returns Some(20-byte key) if address is present, None otherwise.
fn opt_address_to_key(opt: &Option<Address>) -> Option<[u8; 20]> {
    opt.as_ref().map(|a| {
        let mut key = [0u8; 20];
        key.copy_from_slice(a.as_ref());
        key
    })
}

/// Parses U256 amount from log data: first 32 bytes big-endian. Returns 0 if invalid.
/// Uses full 32 bytes and safe conversion to i128 (caps at i128::MAX).
fn parse_amount(data: &Option<hypersync_client::format::Data>) -> i128 {
    let data = match data {
        Some(d) => d.as_ref(),
        None => return 0,
    };
    if data.len() < 32 {
        return 0;
    }
    bytes_be_to_i128(&data[0..32])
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
    let to_key_opt = opt_address_to_key(&tx.to);

    let mut assets = HashSet::new();
    let mut deltas: HashMap<([u8; 20], [u8; 20]), i128> = HashMap::new();
    let mut supply_deltas: HashMap<[u8; 20], i128> = HashMap::new();

    // Native ETH from tx.value (EOA -> tx.to). Skip when zero.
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

    // Full per-address ETH flow from all traces (router→adapter→bridge, WETH, etc.).
    // Also build map: contract -> total ETH received (for WETH-style Deposit linking).
    let mut any_trace_with_value = false;
    let mut eth_received_by_contract: HashMap<[u8; 20], i128> = HashMap::new();
    for trace in traces {
        let val = quantity_to_i128(&trace.value);
        if val <= 0 || trace.from.is_none() || trace.to.is_none() {
            continue;
        }
        any_trace_with_value = true;
        let from_k = address_to_key(&trace.from);
        let to_k = address_to_key(&trace.to);
        assets.insert(Asset::Native);
        *deltas
            .entry((from_k, eth_asset_key()))
            .or_insert(0) -= val;
        *deltas
            .entry((to_k, eth_asset_key()))
            .or_insert(0) += val;
        *eth_received_by_contract.entry(to_k).or_insert(0) += val;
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

    // WETH-style Deposit(address indexed dst, uint256 wad): user sent ETH and same contract
    // received it (trace) and emitted Deposit(dst=user). Treat as user receiving WrappedNative.
    // Skip only if user already received this token via ERC20 Transfer (avoid double-count).
    let transfer_received_tokens: HashSet<[u8; 20]> = deltas
        .iter()
        .filter(|((addr, _), &d)| *addr == from_key && d > 0)
        .map(|((_, token_key), _)| *token_key)
        .collect();
    for log in logs {
        let topics = &log.topics;
        let topic0 = topics.get(0).and_then(|t| t.as_ref());
        let topic0_bytes: &[u8] = topic0.map(|t| t.as_ref()).unwrap_or(&[]);
        if topic0_bytes != WETH_DEPOSIT_TOPIC0 {
            continue;
        }
        let dst = topics
            .get(1)
            .and_then(|x| x.as_ref())
            .map(|t| topic_to_address(t.as_ref()))
            .unwrap_or([0u8; 20]);
        if dst != from_key {
            continue;
        }
        let wad = parse_amount(&log.data);
        if wad <= 0 {
            continue;
        }
        let token_key = address_to_key(&log.address);
        if transfer_received_tokens.contains(&token_key) {
            continue;
        }
        let received = eth_received_by_contract.get(&token_key).copied().unwrap_or(0);
        if received < wad {
            continue;
        }
        assets.insert(Asset::Token(Address::from(token_key)));
        *deltas.entry((from_key, token_key)).or_insert(0) += wad;
        *supply_deltas.entry(token_key).or_insert(0) += wad;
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

    let has_self_destruct = trace_types.contains("suicide") || trace_types.contains("selfdestruct");

    // Internal value movement = ETH moved in traces without changing user net balance.
    // Requires actual trace value (avoids false positives on governance/approvals).
    let user_eth = deltas.get(&(from_key, eth_asset_key())).copied().unwrap_or(0);
    let internal_value_traces =
        any_trace_with_value && user_eth == 0 && traces.len() > 1;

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
        has_self_destruct,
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
    use crate::cbc::classify;
    use hypersync_client::format::{Data, Hex, Quantity, TransactionStatus};
    use hypersync_client::simple_types::{Log, Trace, Transaction};

    #[test]
    fn test_eth_asset_key() {
        assert_eq!(eth_asset_key(), [0u8; 20]);
    }

    #[test]
    fn test_parse_amount_full_32_bytes() {
        // U256 value 1 in first 32 bytes (big-endian): high 31 bytes zero, last byte 1.
        let mut data = vec![0u8; 32];
        data[31] = 1;
        assert_eq!(parse_amount(&Some(Data::from(data))), 1);

        // Value in high word (bytes 0..16) must not be ignored; > i128::MAX caps.
        let mut big = vec![0u8; 32];
        big[0] = 0x80; // would be 2^255 as u256
        assert_eq!(parse_amount(&Some(Data::from(big))), i128::MAX);
    }

    #[test]
    fn test_weth_deposit_detection_and_multi_asset_exchange() {
        // User [1;20] sends 100 wei to WETH contract [2;20]; trace and Deposit(dst=user, wad=100).
        let user = [1u8; 20];
        let weth = [2u8; 20];
        let value_100 = 100i128;

        let mut tx = Transaction::default();
        tx.status = Some(TransactionStatus::Success);
        tx.from = Some(hypersync_client::format::Address::from(user));
        tx.to = Some(hypersync_client::format::Address::from(weth));
        tx.value = Quantity::decode_hex("0x64").ok();

        let trace = Trace {
            from: Some(hypersync_client::format::Address::from(user)),
            to: Some(hypersync_client::format::Address::from(weth)),
            value: Quantity::decode_hex("0x64").ok(),
            trace_address: Some(vec![]),
            type_: Some("call".to_string()),
            ..Default::default()
        };

        let mut topic1 = [0u8; 32];
        topic1[12..32].copy_from_slice(&user);
        let mut wad_data = vec![0u8; 32];
        wad_data[31] = 100;

        let mut log = Log::default();
        log.address = Some(hypersync_client::format::Address::from(weth));
        log.data = Some(Data::from(wad_data));
        log.topics.push(Some(hypersync_client::format::LogArgument::from(WETH_DEPOSIT_TOPIC0)));
        log.topics.push(Some(hypersync_client::format::LogArgument::from(topic1)));

        let logs = [log];
        let traces = [trace];
        let derived = compute_derived(&tx, &logs, &traces);

        assert!(
            user_delta(&derived, user, &Asset::Native) < 0,
            "user should have negative ETH delta"
        );
        assert_eq!(
            user_delta(&derived, user, &Asset::Token(hypersync_client::format::Address::from(weth))),
            value_100,
            "user should receive WETH amount from Deposit"
        );

        let classes = classify(&tx, &derived);
        assert!(
            classes.contains(&crate::cbc::CanonicalBehaviorClass::MultiAssetExchange),
            "WETH deposit tx should classify as MultiAssetExchange"
        );
    }
}
