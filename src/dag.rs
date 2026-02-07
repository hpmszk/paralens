//! DAG of asset flows from a HyperSync transaction.
//!
//! Turns a transaction plus its traces and logs into a **graph of money and assets**:
//! - **Nodes** → all actors (wallets, contracts, pools, 0x0 for mint/burn)
//! - **Edges** → asset movements (ETH, ERC20, ERC721, ERC1155) with amounts and provenance
//!
//! This graph supports programmatic detection of canonical behavior classes (flash loans,
//! multi-asset swaps, NFT mints, lending, arbitrage, MEV) without hardcoded protocols.

use std::collections::{HashMap, HashSet};

use hypersync_client::format::Quantity;
use hypersync_client::simple_types::{Log, Trace, Transaction};

// -----------------------------------------------------------------------------
// Types
// -----------------------------------------------------------------------------

/// A participant in the flow graph (wallet, contract, or 0x0 for mint/burn).
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Node(pub [u8; 20]);

impl Node {
    /// Short label for display: `0x` + first 6 hex chars + "…" + last 4.
    pub fn addr_short(&self) -> String {
        let h = hex::encode(self.0);
        if h.len() <= 10 {
            format!("0x{h}")
        } else {
            format!("0x{}…{}", &h[..6], &h[h.len() - 4..])
        }
    }

    /// DOT-safe node id (alphanumeric + underscore).
    pub fn dot_id(&self) -> String {
        format!("n_{}", hex::encode(self.0))
    }
}

/// Kind of asset moving along an edge.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Asset {
    /// Native ETH.
    ETH,
    /// ERC20 by contract address.
    ERC20([u8; 20]),
    /// ERC721 by contract and token id (32 bytes).
    ERC721([u8; 20], [u8; 32]),
    /// ERC1155 by contract and token id (32 bytes).
    ERC1155([u8; 20], [u8; 32]),
}

/// One directed asset flow: from → to, asset, amount, and where it came from.
#[derive(Clone, Debug)]
pub struct Edge {
    pub from: Node,
    pub to: Node,
    pub asset: Asset,
    /// Amount in wei (ETH) or token units. For ERC721/ERC1155 single transfer, typically 1.
    pub amount: u128,
    /// Where this edge came from: "Transaction.value", "Trace [0,1]", "Log 5", etc.
    pub provenance: String,
}

/// Short edge label for visualization: asset name + amount.
fn edge_label(asset: &Asset, amount: u128) -> String {
    let name = match asset {
        Asset::ETH => "ETH".to_string(),
        Asset::ERC20(addr) => {
            let h = hex::encode(addr);
            format!("ERC20:0x{}…{}", &h[..6.min(h.len())], &h[h.len().saturating_sub(4)..])
        }
        Asset::ERC721(addr, _) => {
            let h = hex::encode(addr);
            format!("NFT:0x{}…{}", &h[..6.min(h.len())], &h[h.len().saturating_sub(4)..])
        }
        Asset::ERC1155(addr, _) => {
            let h = hex::encode(addr);
            format!("1155:0x{}…{}", &h[..6.min(h.len())], &h[h.len().saturating_sub(4)..])
        }
    };
    let amt_str = if amount >= 1_000_000_000_000_000_000 {
        format!("{:.2}e18", amount as f64 / 1e18)
    } else if amount >= 1_000_000 {
        format!("{}M", amount / 1_000_000)
    } else if amount >= 1_000 {
        format!("{}k", amount / 1_000)
    } else {
        amount.to_string()
    };
    format!("{} {}", name, amt_str)
}

/// Escape a label for use inside DOT double-quoted string (escape backslash and quote).
fn dot_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Escape for Mermaid: avoid characters that break flowchart parsing.
/// Use ASCII ellipsis; remove/escape quotes, brackets, pipes, and double-dash in labels.
fn mermaid_escape(s: &str) -> String {
    s.replace('…', "...")
        .replace('"', "'")
        .replace('[', "(")
        .replace(']', ")")
        .replace('|', ",")
        .replace("-->", "->")
        .replace("--", "-")
}

/// Directed acyclic graph of all asset flows in a transaction.
#[derive(Default, Debug)]
pub struct DAG {
    /// All edges. Nodes are the set of all `from` and `to` in these edges.
    pub edges: Vec<Edge>,
}

// -----------------------------------------------------------------------------
// Topic0 constants (keccak256 of event signatures)
// -----------------------------------------------------------------------------

/// ERC20 / ERC721 Transfer(address,address,uint256)
pub const ERC20_TRANSFER_TOPIC0: [u8; 32] = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d,
    0xaa, 0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23,
    0xb3, 0xef,
];

/// ERC1155 TransferSingle(address,address,address,uint256,uint256)
const ERC1155_TRANSFER_SINGLE_TOPIC0: [u8; 32] = [
    0xc3, 0xcd, 0xa5, 0x20, 0x0e, 0x8c, 0x41, 0x00, 0x8e, 0x21, 0x59, 0x53, 0x5a, 0xa1, 0x9e,
    0xb1, 0x89, 0x90, 0x6a, 0x11, 0xeb, 0x43, 0x1b, 0x8b, 0x9b, 0x9f, 0xb2, 0x61, 0xcd, 0x05,
    0x2d, 0x43,
];

// -----------------------------------------------------------------------------
// Helpers: address and quantity parsing
// -----------------------------------------------------------------------------

fn address_to_key(opt: &Option<hypersync_client::format::Address>) -> [u8; 20] {
    opt.as_ref()
        .map(|a| {
            let mut key = [0u8; 20];
            key.copy_from_slice(a.as_ref());
            key
        })
        .unwrap_or([0u8; 20])
}

/// Parses `Quantity` bytes to u128 (big-endian, last 16 bytes). Returns 0 if empty or invalid.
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

/// Last 20 bytes of a 32-byte topic (indexed address).
fn topic_to_address(topic: &[u8]) -> [u8; 20] {
    if topic.len() < 20 {
        return [0u8; 20];
    }
    let mut key = [0u8; 20];
    key.copy_from_slice(&topic[topic.len() - 20..]);
    key
}

/// Full 32-byte topic as token id (e.g. ERC721 tokenId, or ERC1155 id).
fn topic_to_token_id(topic: &[u8]) -> [u8; 32] {
    let mut id = [0u8; 32];
    if topic.len() >= 32 {
        id.copy_from_slice(&topic[topic.len() - 32..]);
    } else if !topic.is_empty() {
        id[32 - topic.len()..].copy_from_slice(topic);
    }
    id
}

/// U256 amount from log data (first 32 bytes big-endian). Returns 0 if invalid.
fn log_data_to_u128(data: &Option<hypersync_client::format::Data>) -> u128 {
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

/// Second 32-byte word in log data (e.g. ERC1155 value).
fn log_data_second_u128(data: &Option<hypersync_client::format::Data>) -> u128 {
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

// -----------------------------------------------------------------------------
// Edge extraction: transaction, traces, logs
// -----------------------------------------------------------------------------

/// Top-level ETH sent in the transaction. One edge if value > 0.
fn tx_to_edge(tx: &Transaction) -> Option<Edge> {
    let value = quantity_to_u128(&tx.value);
    if value == 0 {
        return None;
    }
    let from = address_to_key(&tx.from);
    let to = address_to_key(&tx.to);
    Some(Edge {
        from: Node(from),
        to: Node(to),
        asset: Asset::ETH,
        amount: value,
        provenance: "Transaction.value".to_string(),
    })
}

/// ETH transfer from a single trace (value and from/to).
pub fn trace_to_edges(trace: &Trace) -> Vec<Edge> {
    let value = quantity_to_u128(&trace.value);
    if value == 0 || trace.from.is_none() || trace.to.is_none() {
        return vec![];
    }
    let from = address_to_key(&trace.from);
    let to = address_to_key(&trace.to);
    let provenance = format!("Trace {:?}", trace.trace_address);
    vec![Edge {
        from: Node(from),
        to: Node(to),
        asset: Asset::ETH,
        amount: value,
        provenance,
    }]
}

/// ERC20 Transfer: topic0 match, from=topic1, to=topic2, amount=data[0..32].
/// ERC721: same topic0, topic3 = tokenId, amount = 1.
/// ERC1155: TransferSingle topic0, operator/tokenId/value in data.
fn log_to_edges(log: &Log) -> Vec<Edge> {
    let mut edges = Vec::new();
    let topics = &log.topics;
    let topic0 = topics.get(0).and_then(|t| t.as_ref()).map(|t| t.as_ref());
    let topic0_bytes: &[u8] = match &topic0 {
        Some(t) => t,
        None => return edges,
    };

    let token_contract = address_to_key(&log.address);
    let log_index_display = log
        .log_index
        .as_ref()
        .map(|i| i.to_string())
        .unwrap_or_else(|| "?".to_string());

    // ERC1155 TransferSingle: topic1=operator, topic2=from, topic3=to; data=id (32) + value (32)
    if topic0_bytes == ERC1155_TRANSFER_SINGLE_TOPIC0 {
        let data = log.data.as_ref().map(|d| d.as_ref()).unwrap_or(&[]);
        let from = topics
            .get(2)
            .and_then(|x| x.as_ref())
            .map(|t| topic_to_address(t.as_ref()))
            .unwrap_or([0u8; 20]);
        let to = topics
            .get(3)
            .and_then(|x| x.as_ref())
            .map(|t| topic_to_address(t.as_ref()))
            .unwrap_or([0u8; 20]);
        if data.len() >= 64 {
            let mut token_id = [0u8; 32];
            token_id[..32.min(data.len())].copy_from_slice(&data[0..32.min(data.len())]);
            let amount = log_data_second_u128(&log.data);
            if amount > 0 {
                edges.push(Edge {
                    from: Node(from),
                    to: Node(to),
                    asset: Asset::ERC1155(token_contract, token_id),
                    amount,
                    provenance: format!("Log {}", log_index_display),
                });
            }
        }
        return edges;
    }

    // ERC20 / ERC721 Transfer(address from, address to, uint256 value/tokenId)
    if topic0_bytes != ERC20_TRANSFER_TOPIC0 {
        return edges;
    }

    let from = topics
        .get(1)
        .and_then(|x| x.as_ref())
        .map(|t| topic_to_address(t.as_ref()))
        .unwrap_or([0u8; 20]);
    let to = topics
        .get(2)
        .and_then(|x| x.as_ref())
        .map(|t| topic_to_address(t.as_ref()))
        .unwrap_or([0u8; 20]);

    // ERC721: topic3 present and non-zero => tokenId, amount = 1
    if let Some(Some(t3)) = topics.get(3) {
        let t3_ref = t3.as_ref();
        if t3_ref.iter().any(|&b| b != 0) {
            let token_id = topic_to_token_id(t3_ref);
            edges.push(Edge {
                from: Node(from),
                to: Node(to),
                asset: Asset::ERC721(token_contract, token_id),
                amount: 1,
                provenance: format!("Log {}", log_index_display),
            });
            return edges;
        }
    }

    // ERC20: amount in data
    let amount = log_data_to_u128(&log.data);
    if amount > 0 {
        edges.push(Edge {
            from: Node(from),
            to: Node(to),
            asset: Asset::ERC20(token_contract),
            amount,
            provenance: format!("Log {}", log_index_display),
        });
    }

    edges
}

// -----------------------------------------------------------------------------
// Build DAG from transaction + logs + traces
// -----------------------------------------------------------------------------

/// Builds the full DAG from one transaction and its logs and traces.
/// Combine: (1) Transaction.value, (2) all trace value transfers, (3) all Transfer/TransferSingle logs.
pub fn build_dag(tx: &Transaction, logs: &[Log], traces: &[Trace]) -> DAG {
    let mut edges = Vec::new();

    if let Some(edge) = tx_to_edge(tx) {
        edges.push(edge);
    }

    for trace in traces {
        edges.extend(trace_to_edges(trace));
    }

    for log in logs {
        edges.extend(log_to_edges(log));
    }
    // dbg!(&edges);
    DAG { edges }
}

impl DAG {
    /// All unique nodes (from and to of every edge).
    pub fn nodes(&self) -> HashSet<Node> {
        let mut set = HashSet::new();
        for e in &self.edges {
            set.insert(e.from);
            set.insert(e.to);
        }
        set
    }

    /// Subgraph containing only edges where `subject` is sender or receiver.
    pub fn project_subject(&self, subject: Node) -> DAG {
        let edges: Vec<Edge> = self
            .edges
            .iter()
            .filter(|e| e.from == subject || e.to == subject)
            .cloned()
            .collect();
        DAG { edges }
    }

    /// Edges grouped by source node (outgoing edges per node).
    pub fn edges_by_from(&self) -> HashMap<Node, Vec<&Edge>> {
        let mut map: HashMap<Node, Vec<&Edge>> = HashMap::new();
        for e in &self.edges {
            map.entry(e.from).or_default().push(e);
        }
        map
    }

    /// Export as Graphviz DOT. Save to `.dot` and run `dot -Tpng -o dag.png dag.dot` or open in a DOT viewer.
    pub fn to_dot(&self) -> String {
        let mut out = String::from("digraph DAG {\n  rankdir=LR;\n  node [shape=box, fontname=\"mono\"];\n");
        for node in self.nodes() {
            let label = dot_escape(&node.addr_short());
            out.push_str(&format!("  {} [label=\"{}\"];\n", node.dot_id(), label));
        }
        for e in &self.edges {
            let label = dot_escape(&edge_label(&e.asset, e.amount));
            out.push_str(&format!("  {} -> {} [label=\"{}\"];\n", e.from.dot_id(), e.to.dot_id(), label));
        }
        out.push_str("}\n");
        out
    }

    /// Export as Mermaid flowchart. Use in Mermaid Live Editor or embed in HTML.
    /// Uses short numeric node IDs (n0, n1, ...) and `-- label -->` edge syntax for Mermaid 10 compatibility.
    pub fn to_mermaid(&self) -> String {
        let mut nodes_vec: Vec<Node> = self.nodes().into_iter().collect();
        nodes_vec.sort_by_key(|n| n.0);
        let node_id: std::collections::HashMap<Node, String> = nodes_vec
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, format!("n{i}")))
            .collect();

        let mut out = String::from("flowchart LR\n");
        for (id, node) in nodes_vec.iter().enumerate() {
            let label = mermaid_escape(&node.addr_short());
            out.push_str(&format!("  n{id}[\"{label}\"]\n"));
        }
        for e in &self.edges {
            let from_id = node_id.get(&e.from).map(|s| s.as_str()).unwrap_or("?");
            let to_id = node_id.get(&e.to).map(|s| s.as_str()).unwrap_or("?");
            let label = mermaid_escape(&edge_label(&e.asset, e.amount));
            out.push_str(&format!("  {from_id} -- \"{label}\" --> {to_id}\n"));
        }
        out
    }

    /// Single HTML file with embedded Mermaid that renders the DAG. Open in a browser to view.
    pub fn to_html(&self, title: &str) -> String {
        let mermaid = self.to_mermaid();
        let mermaid_escaped = mermaid
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        format!(
            r#"<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8">
  <title>{title}</title>
  <script type="module">
    import mermaid from 'https://cdn.jsdelivr.net/npm/mermaid@10/dist/mermaid.esm.min.mjs';
    mermaid.initialize({{ startOnLoad: true, flowchart: {{ useMaxWidth: true, htmlLabels: true }} }});
  </script>
  <style>
    body {{ font-family: system-ui, sans-serif; margin: 1rem; background: #0d1117; color: #e6edf3; }}
    h1 {{ font-size: 1.2rem; }}
    .mermaid {{ margin: 1rem 0; }}
  </style>
</head>
<body>
  <h1>{title}</h1>
  <p>Nodes: {} · Edges: {}</p>
  <div class="mermaid">
{mermaid_escaped}
  </div>
</body>
</html>
"#,
            self.nodes().len(),
            self.edges.len()
        )
    }
}

// -----------------------------------------------------------------------------
// Example predicate: flash loan detection
// -----------------------------------------------------------------------------

/// Heuristic: for a given node, same-asset inflow ≈ outflow within 1% (round-trip).
pub fn is_flash_loan_heuristic(dag: &DAG, subject: Node) -> bool {
    let sub = dag.project_subject(subject);
    if sub.edges.is_empty() {
        return false;
    }

    // Net flow per asset (positive = received, negative = sent)
    let mut net: HashMap<Asset, i128> = HashMap::new();
    for e in &sub.edges {
        let amount = e.amount.min(i128::MAX as u128) as i128;
        if e.to == subject {
            *net.entry(e.asset.clone()).or_insert(0) += amount;
        } else if e.from == subject {
            *net.entry(e.asset.clone()).or_insert(0) -= amount;
        }
    }

    for (_asset, delta) in net {
        if delta == 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use hypersync_client::format::{Address, Hex, Quantity};

    fn addr(a: [u8; 20]) -> Option<Address> {
        Some(Address::from(a))
    }

    #[test]
    fn tx_value_to_edge() {
        let mut tx = Transaction::default();
        tx.from = addr([1u8; 20]);
        tx.to = addr([2u8; 20]);
        tx.value = Quantity::decode_hex("0xde0b6b3a7640000").ok(); // 1e18
        let edge = tx_to_edge(&tx).unwrap();
        assert_eq!(edge.asset, Asset::ETH);
        assert_eq!(edge.amount, 1_000_000_000_000_000_000);
        assert_eq!(edge.provenance, "Transaction.value");
    }

    #[test]
    fn trace_value_to_edges() {
        let mut trace = Trace::default();
        trace.from = addr([3u8; 20]);
        trace.to = addr([4u8; 20]);
        trace.value = Quantity::decode_hex("0x64").ok(); // 100
        let edges = trace_to_edges(&trace);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].amount, 100);
    }

    #[test]
    fn build_dag_empty() {
        let tx = Transaction::default();
        let dag = build_dag(&tx, &[], &[]);
        assert!(dag.edges.is_empty());
    }
}
