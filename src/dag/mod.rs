//! Production DAG engine: asset-flow graph from transaction, logs, and traces.
//! Field enums for block/tx/log/trace come from `hypersync_client::net_types`.
//!
//! ## Counting rules (no double-counting)
//!
//! 1. **Native ETH (value)**  
//!    - **Transaction**: Add exactly one edge for `tx.value` (tx.from → tx.to).  
//!    - **Traces**: Add an edge for `trace.value` only when the trace is a **sub-call**
//!      (non-empty `trace_address`). The root call (empty or missing `trace_address`) is the
//!      same as the transaction value — we do not add it again.
//!
//! 2. **Token transfers (ERC20 / ERC721 / ERC1155)**  
//!    - Counted **only from logs** (Transfer / TransferSingle / TransferBatch).  
//!    - Traces do not carry token balance changes; no overlap with logs.
//!
//! 3. **Order of application**  
//!    - First: one tx-value edge (if tx.value > 0).  
//!    - Then: trace-value edges for sub-calls only.  
//!    - Then: log-derived token edges.  
//!    - No other source is used for the same asset flow.

use std::collections::{HashMap, HashSet};
use std::fmt;

use hypersync_client::format::{Address, Data, Quantity};
use hypersync_client::simple_types::{Log, Trace, Transaction};

pub const ERC20_TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa,
    0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];
pub const ERC1155_TRANSFER_SINGLE_TOPIC0: [u8; 32] = [
    0xc3, 0xcd, 0xa5, 0x20, 0x0e, 0x8c, 0x41, 0x00, 0x8e, 0x21, 0x59, 0x53, 0x5a, 0xa1, 0x9e, 0xb1,
    0x89, 0x90, 0x6a, 0x11, 0xeb, 0x43, 0x1b, 0x8b, 0x9b, 0x9f, 0xb2, 0x61, 0xcd, 0x05, 0x2d, 0x43,
];
pub const ERC1155_TRANSFER_BATCH_TOPIC0: [u8; 32] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x4a, 0x39, 0xdc, 0x06, 0xd6, 0x43, 0x5e, 0x3c, 0x8d, 0x8e, 0x2b, 0x0e, 0x2b, 0x0e, 0x2b, 0x0e,
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Node(pub [u8; 20]);

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Node({})", self.hex())
    }
}

impl Node {
    pub fn hex(&self) -> String {
        format!("0x{}", hex::encode(self.0))
    }
    pub fn from_slice(b: &[u8]) -> Self {
        let mut key = [0u8; 20];
        let len = b.len().min(20);
        key[20 - len..].copy_from_slice(&b[b.len().saturating_sub(20)..]);
        Node(key)
    }
    pub fn is_zero(&self) -> bool {
        self.0 == [0u8; 20]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Asset {
    ETH,
    ERC20([u8; 20]),
    ERC721([u8; 20], [u8; 32]),
    ERC1155([u8; 20], [u8; 32]),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EdgeSource {
    TxValue,
    LogTransfer { log_index: u32 },
    TraceValue { trace_address: Vec<u32> },
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub index: usize,
    pub from: Node,
    pub to: Node,
    pub asset: Asset,
    pub amount: u128,
    pub timestamp: u64,
    pub source: EdgeSource,
}

#[derive(Clone, Debug, Default)]
pub struct DAG {
    pub edges: Vec<Edge>,
}

fn address_to_node(opt: &Option<Address>) -> Node {
    opt.as_ref()
        .map(|a| Node::from_slice(a.as_ref()))
        .unwrap_or(Node([0u8; 20]))
}

#[inline]
pub fn parse_block_timestamp(q: &Option<Quantity>) -> u64 {
    quantity_to_u128(q).min(u64::MAX as u128) as u64
}

fn quantity_to_u128(q: &Option<Quantity>) -> u128 {
    let b = match q.as_ref() {
        Some(q) => q.as_ref(),
        None => return 0,
    };
    if b.is_empty() {
        return 0;
    }
    let b = if b.len() > 32 { &b[b.len() - 32..] } else { b };
    let low = &b[b.len().saturating_sub(16)..];
    let mut arr = [0u8; 16];
    arr[16 - low.len()..].copy_from_slice(low);
    u128::from_be_bytes(arr)
}

fn topic_to_address(topic: &[u8]) -> [u8; 20] {
    if topic.len() < 20 {
        return [0u8; 20];
    }
    let mut key = [0u8; 20];
    key.copy_from_slice(&topic[topic.len() - 20..]);
    key
}

fn topic_to_token_id(topic: &[u8]) -> [u8; 32] {
    let mut id = [0u8; 32];
    if topic.len() >= 32 {
        id.copy_from_slice(&topic[topic.len() - 32..]);
    } else if !topic.is_empty() {
        id[32 - topic.len()..].copy_from_slice(topic);
    }
    id
}

fn log_data_to_u128(data: &Option<Data>) -> u128 {
    let data = match data {
        Some(d) => d.as_ref(),
        None => return 0,
    };
    if data.len() < 32 {
        return 0;
    }
    let b = &data[0..32];
    let low = &b[b.len().saturating_sub(16)..];
    let mut arr = [0u8; 16];
    arr[16 - low.len()..].copy_from_slice(low);
    u128::from_be_bytes(arr)
}

fn log_data_second_u128(data: &Option<Data>) -> u128 {
    let data = match data {
        Some(d) => d.as_ref(),
        None => return 0,
    };
    if data.len() < 64 {
        return 0;
    }
    let b = &data[32..64];
    let low = &b[b.len().saturating_sub(16)..];
    let mut arr = [0u8; 16];
    arr[16 - low.len()..].copy_from_slice(low);
    u128::from_be_bytes(arr)
}

fn log_topic_bytes(log: &Log, index: usize) -> Option<&[u8]> {
    let topic = log.topics.get(index).and_then(|t| t.as_ref())?;
    let slice = topic.as_ref();
    if slice.len() >= 32 {
        Some(&slice[slice.len() - 32..])
    } else {
        Some(slice)
    }
}

fn log_topic0_matches(log: &Log, sig: &[u8; 32]) -> bool {
    match log_topic_bytes(log, 0) {
        Some(t) => t.len() >= 32 && &t[t.len() - 32..] == sig,
        None => false,
    }
}

fn read_u256_u128(data: &[u8], offset: usize) -> u128 {
    if data.len() < offset + 32 {
        return 0;
    }
    let b = &data[offset..offset + 32];
    let low = &b[b.len().saturating_sub(16)..];
    let mut arr = [0u8; 16];
    arr[16 - low.len()..].copy_from_slice(low);
    u128::from_be_bytes(arr)
}

fn tx_to_edge(tx: &Transaction, block_timestamp: u64, index: &mut usize) -> Option<Edge> {
    let value = quantity_to_u128(&tx.value);
    if value == 0 {
        return None;
    }
    let idx = *index;
    *index += 1;
    Some(Edge {
        index: idx,
        from: address_to_node(&tx.from),
        to: address_to_node(&tx.to),
        asset: Asset::ETH,
        amount: value,
        timestamp: block_timestamp,
        source: EdgeSource::TxValue,
    })
}

/// Root call: trace_address is None or empty. Its value is already counted as tx.value.
fn is_root_trace(trace: &Trace) -> bool {
    trace
        .trace_address
        .as_ref()
        .map(|v| v.is_empty())
        .unwrap_or(true)
}

fn trace_to_edges(trace: &Trace, block_timestamp: u64, index: &mut usize) -> Vec<Edge> {
    if is_root_trace(trace) {
        return vec![];
    }
    let value = quantity_to_u128(&trace.value);
    if value == 0 || trace.from.is_none() || trace.to.is_none() {
        return vec![];
    }
    let trace_address: Vec<u32> = trace
        .trace_address
        .as_ref()
        .map(|v| v.iter().map(|&u| u as u32).collect())
        .unwrap_or_default();
    let idx = *index;
    *index += 1;
    vec![Edge {
        index: idx,
        from: address_to_node(&trace.from),
        to: address_to_node(&trace.to),
        asset: Asset::ETH,
        amount: value,
        timestamp: block_timestamp,
        source: EdgeSource::TraceValue { trace_address },
    }]
}

fn log_to_edges_batch(
    log: &Log,
    token_contract: [u8; 20],
    block_timestamp: u64,
    index: &mut usize,
) -> Vec<Edge> {
    let data = match log.data.as_ref() {
        Some(d) => d.as_ref(),
        None => return vec![],
    };
    if data.len() < 64 {
        return vec![];
    }
    let from = log_topic_bytes(log, 2).map(topic_to_address).unwrap_or([0u8; 20]);
    let to = log_topic_bytes(log, 3).map(topic_to_address).unwrap_or([0u8; 20]);
    let ids_offset = usize::try_from(read_u256_u128(data, 0)).unwrap_or(0);
    let values_offset = usize::try_from(read_u256_u128(data, 32)).unwrap_or(0);
    if ids_offset + 32 > data.len() || values_offset + 32 > data.len() {
        return vec![];
    }
    let ids_count = read_u256_u128(data, ids_offset) as usize;
    let values_count = read_u256_u128(data, values_offset) as usize;
    let count = ids_count.min(values_count);
    let ids_start = ids_offset + 32;
    let values_start = values_offset + 32;
    let log_index = log
        .log_index
        .as_ref()
        .map(|i| (**i).min(u32::MAX as u64) as u32)
        .unwrap_or(0);
    let mut edges = Vec::with_capacity(count);
    for i in 0..count {
        let id_start = ids_start + i * 32;
        let val_start = values_start + i * 32;
        if id_start + 32 <= data.len() && val_start + 32 <= data.len() {
            let mut token_id = [0u8; 32];
            token_id.copy_from_slice(&data[id_start..id_start + 32]);
            let amount = read_u256_u128(data, val_start);
            if amount > 0 {
                let idx = *index;
                *index += 1;
                edges.push(Edge {
                    index: idx,
                    from: Node(from),
                    to: Node(to),
                    asset: Asset::ERC1155(token_contract, token_id),
                    amount,
                    timestamp: block_timestamp,
                    source: EdgeSource::LogTransfer { log_index },
                });
            }
        }
    }
    edges
}

fn log_to_edges(log: &Log, block_timestamp: u64, index: &mut usize) -> Vec<Edge> {
    let token_contract = log
        .address
        .as_ref()
        .map(|a| {
            let s = a.as_ref();
            let mut key = [0u8; 20];
            key.copy_from_slice(if s.len() >= 20 { &s[s.len() - 20..] } else { s });
            key
        })
        .unwrap_or([0u8; 20]);
    let log_index = log
        .log_index
        .as_ref()
        .map(|i| (**i).min(u32::MAX as u64) as u32)
        .unwrap_or(0);

    if log_topic0_matches(log, &ERC1155_TRANSFER_BATCH_TOPIC0) {
        return log_to_edges_batch(log, token_contract, block_timestamp, index);
    }
    if log_topic0_matches(log, &ERC1155_TRANSFER_SINGLE_TOPIC0) {
        let data = log.data.as_ref().map(|d| d.as_ref()).unwrap_or(&[]);
        if data.len() >= 64 {
            let from = log_topic_bytes(log, 2).map(topic_to_address).unwrap_or([0u8; 20]);
            let to = log_topic_bytes(log, 3).map(topic_to_address).unwrap_or([0u8; 20]);
            let mut token_id = [0u8; 32];
            token_id[..32.min(data.len())].copy_from_slice(&data[0..32.min(data.len())]);
            let amount = log_data_second_u128(&log.data);
            if amount > 0 {
                let idx = *index;
                *index += 1;
                return vec![Edge {
                    index: idx,
                    from: Node(from),
                    to: Node(to),
                    asset: Asset::ERC1155(token_contract, token_id),
                    amount,
                    timestamp: block_timestamp,
                    source: EdgeSource::LogTransfer { log_index },
                }];
            }
        }
        return vec![];
    }
    if !log_topic0_matches(log, &ERC20_TRANSFER_TOPIC0) {
        return vec![];
    }

    let from = log_topic_bytes(log, 1).map(topic_to_address).unwrap_or([0u8; 20]);
    let to = log_topic_bytes(log, 2).map(topic_to_address).unwrap_or([0u8; 20]);

    if let Some(t3) = log.topics.get(3).and_then(|o| o.as_ref()) {
        let t3_ref = t3.as_ref();
        if t3_ref.iter().any(|&b| b != 0) {
            let token_id = topic_to_token_id(t3_ref);
            let idx = *index;
            *index += 1;
            return vec![Edge {
                index: idx,
                from: Node(from),
                to: Node(to),
                asset: Asset::ERC721(token_contract, token_id),
                amount: 1,
                timestamp: block_timestamp,
                source: EdgeSource::LogTransfer { log_index },
            }];
        }
    }

    let amount = log_data_to_u128(&log.data);
    if amount > 0 {
        let idx = *index;
        *index += 1;
        return vec![Edge {
            index: idx,
            from: Node(from),
            to: Node(to),
            asset: Asset::ERC20(token_contract),
            amount,
            timestamp: block_timestamp,
            source: EdgeSource::LogTransfer { log_index },
        }];
    }
    vec![]
}

/// Builds the DAG from one transaction, logs, traces, and block timestamp.
pub fn build_dag(
    tx: &Transaction,
    logs: &[Log],
    traces: &[Trace],
    block_timestamp: u64,
) -> DAG {
    let mut edges = Vec::new();
    let mut index = 0usize;
    if let Some(edge) = tx_to_edge(tx, block_timestamp, &mut index) {
        edges.push(edge);
    }
    for trace in traces {
        edges.extend(trace_to_edges(trace, block_timestamp, &mut index));
    }
    for log in logs {
        edges.extend(log_to_edges(log, block_timestamp, &mut index));
    }
    DAG { edges }
}

impl DAG {
    pub fn nodes(&self) -> HashSet<Node> {
        let mut set = HashSet::new();
        for e in &self.edges {
            set.insert(e.from);
            set.insert(e.to);
        }
        set
    }
    pub fn project_subject(&self, subject: Node) -> DAG {
        let edges = self
            .edges
            .iter()
            .filter(|e| e.from == subject || e.to == subject)
            .cloned()
            .collect();
        DAG { edges }
    }
    pub fn edges_by_from(&self) -> HashMap<Node, Vec<&Edge>> {
        let mut map: HashMap<Node, Vec<&Edge>> = HashMap::new();
        for e in &self.edges {
            map.entry(e.from).or_default().push(e);
        }
        map
    }
    pub fn net_flows(&self) -> HashMap<(Node, Asset), i128> {
        let mut map = HashMap::new();
        for e in &self.edges {
            *map.entry((e.from, e.asset)).or_insert(0) -= e.amount as i128;
            *map.entry((e.to, e.asset)).or_insert(0) += e.amount as i128;
        }
        map
    }
}
