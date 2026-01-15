//! Enriched types for classification: string addresses, symbol/decimals, TxContext.
//! AssetKind is structural (from chain) or semantic (metadata override); see metadata::asset_kind.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use hypersync_client::simple_types::{Log, Trace};
use serde::Deserialize;

/// Kind of asset: structural (ERC20/721/1155 from logs) or semantic (ReceiptToken, DebtToken from metadata).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum AssetKind {
    FungibleStandard,
    Nft721,
    Nft1155,
    ReceiptToken,
    DebtToken,
    Other,
}

#[derive(Debug, Clone, Eq)]
pub struct Node {
    pub address: String,
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.address == other.address
    }
}

impl Hash for Node {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.address.hash(state);
    }
}

#[derive(Debug, Clone, Eq)]
pub struct Asset {
    pub contract_address: Option<String>,
    pub symbol: String,
    pub decimals: u8,
    /// Structural kind from edge construction (ERC20/721/1155); metadata may override for semantic kind.
    pub detected_standard: AssetKind,
}

impl PartialEq for Asset {
    fn eq(&self, other: &Self) -> bool {
        self.contract_address == other.contract_address
            && self.symbol == other.symbol
            && self.decimals == other.decimals
            && self.detected_standard == other.detected_standard
    }
}

impl Hash for Asset {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.contract_address.hash(state);
        self.symbol.hash(state);
        self.decimals.hash(state);
        self.detected_standard.hash(state);
    }
}

#[derive(Debug, Clone)]
pub enum EdgeSource {
    TxValue,
    LogTransfer { log_index: u32 },
    TraceValue { trace_address: Vec<u32> },
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub index: usize,
    pub from: Node,
    pub to: Node,
    pub asset: Asset,
    pub raw_amount: i128,
    pub timestamp: u64,
    pub source: EdgeSource,
}

#[derive(Debug, Clone)]
pub struct BalanceStep {
    pub delta: i128,
    pub balance_after: i128,
    pub timestamp: u64,
}

#[derive(Debug, Clone)]
pub struct TxContext {
    pub tx_hash: String,
    pub subject: Node,
    pub block_number: u64,
    pub timestamp: u64,
    pub edges: Vec<Edge>,
    pub logs: Vec<Log>,
    pub traces: Vec<Trace>,
}

/// Per-node, per-asset balance history from edges.
pub fn compute_deltas(edges: &[Edge]) -> HashMap<Node, HashMap<Asset, Vec<BalanceStep>>> {
    let mut balances: HashMap<Node, HashMap<Asset, i128>> = HashMap::new();
    let mut history: HashMap<Node, HashMap<Asset, Vec<BalanceStep>>> = HashMap::new();
    let mut sorted = edges.to_vec();
    sorted.sort_by_key(|e| e.timestamp);
    for edge in sorted {
        let asset = edge.asset.clone();
        let sender_balances = balances.entry(edge.from.clone()).or_default();
        let sender_balance = sender_balances.entry(asset.clone()).or_insert(0);
        *sender_balance -= edge.raw_amount;
        history
            .entry(edge.from.clone())
            .or_default()
            .entry(asset.clone())
            .or_default()
            .push(BalanceStep {
                delta: -edge.raw_amount,
                balance_after: *sender_balance,
                timestamp: edge.timestamp,
            });
        let receiver_balances = balances.entry(edge.to.clone()).or_default();
        let receiver_balance = receiver_balances.entry(asset.clone()).or_insert(0);
        *receiver_balance += edge.raw_amount;
        history
            .entry(edge.to.clone())
            .or_default()
            .entry(asset)
            .or_default()
            .push(BalanceStep {
                delta: edge.raw_amount,
                balance_after: *receiver_balance,
                timestamp: edge.timestamp,
            });
    }
    history
}
