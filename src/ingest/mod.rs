//! HyperSync → TxContext: build DAG and enrich with metadata.

use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use hypersync_client::QueryResponse;

use crate::dag::{self, Asset as DagAsset, EdgeSource as DagEdgeSource};
use crate::metadata::Metadata;
use crate::model::{Asset, AssetKind, Edge, EdgeSource, Node, TxContext};

/// Normalize tx hash for comparison: lowercase, 0x prefix.
fn normalize_hash(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.starts_with("0x") {
        s
    } else {
        format!("0x{s}")
    }
}

/// Extract one transaction bundle from a HyperSync query response by transaction hash.
///
/// Flattens batched blocks/transactions/logs/traces, finds the matching transaction,
/// its block (by block_number), and all logs/traces with that transaction_hash.
/// Returns `None` if the transaction is not found or block is missing.
pub fn bundle_from_response(
    response: &QueryResponse,
    tx_hash: &str,
) -> Option<HypersyncTxBundle> {
    let want = normalize_hash(tx_hash);
    let blocks: Vec<Block> = response.data.blocks.iter().flatten().cloned().collect();
    let transactions: Vec<Transaction> = response
        .data
        .transactions
        .iter()
        .flatten()
        .cloned()
        .collect();
    let all_logs: Vec<Log> = response.data.logs.iter().flatten().cloned().collect();
    let all_traces: Vec<Trace> = response.data.traces.iter().flatten().cloned().collect();
    // dbg!("traces",&all_traces);
    let tx = transactions
        .into_iter()
        .find(|t| t.hash.as_ref().map(|h| normalize_hash(&h.to_string())) == Some(want.clone()))?;
    let block_number = tx.block_number.as_ref().map(|n| u64::from(*n))?;
    let block = blocks
        .into_iter()
        .find(|b| b.number.as_ref().map(|n| u64::from(*n)) == Some(block_number))?;
    let logs: Vec<Log> = all_logs
        .into_iter()
        .filter(|l| {
            l.transaction_hash
                .as_ref()
                .map(|h| normalize_hash(&h.to_string())) == Some(want.clone())
        })
        .collect();
    let traces: Vec<Trace> = all_traces
        .into_iter()
        .filter(|t| {
            t.transaction_hash
                .as_ref()
                .map(|h| normalize_hash(&h.to_string())) == Some(want.clone())
        })
        .collect();
    Some(HypersyncTxBundle {
        block,
        transaction: tx,
        logs,
        traces,
    })
}

fn to_node(n: &dag::Node) -> Node {
    Node {
        address: n.hex(),
    }
}

fn to_asset(a: DagAsset, meta: &Metadata) -> Asset {
    match a {
        DagAsset::ETH => Asset {
            contract_address: None,
            symbol: "ETH".to_string(),
            decimals: 18,
            detected_standard: AssetKind::FungibleStandard,
        },
        DagAsset::ERC20(addr) => {
            let hex_addr = format!("0x{}", hex::encode(addr));
            let mut asset = meta.asset_for_contract(&hex_addr);
            asset.detected_standard = AssetKind::FungibleStandard;
            asset
        }
        DagAsset::ERC721(addr, _) => {
            let hex_addr = format!("0x{}", hex::encode(addr));
            let mut asset = meta.asset_for_contract(&hex_addr);
            asset.detected_standard = AssetKind::Nft721;
            asset
        }
        DagAsset::ERC1155(addr, _) => {
            let hex_addr = format!("0x{}", hex::encode(addr));
            let mut asset = meta.asset_for_contract(&hex_addr);
            asset.detected_standard = AssetKind::Nft1155;
            asset
        }
    }
}

fn to_source(s: &DagEdgeSource) -> EdgeSource {
    match s {
        DagEdgeSource::TxValue => EdgeSource::TxValue,
        DagEdgeSource::LogTransfer { log_index } => EdgeSource::LogTransfer {
            log_index: *log_index,
        },
        DagEdgeSource::TraceValue { trace_address } => EdgeSource::TraceValue {
            trace_address: trace_address.clone(),
        },
    }
}

#[derive(Debug, Clone)]
pub struct HypersyncTxBundle {
    pub block: Block,
    pub transaction: Transaction,
    pub logs: Vec<Log>,
    pub traces: Vec<Trace>,
}

pub struct TxContextBuilder<'a> {
    metadata: &'a Metadata,
}

impl<'a> TxContextBuilder<'a> {
    pub fn new(metadata: &'a Metadata) -> Self {
        Self { metadata }
    }

    pub fn from_hypersync(
        &self,
        bundle: HypersyncTxBundle,
        subject_address: String,
    ) -> anyhow::Result<TxContext> {
        let HypersyncTxBundle {
            block,
            transaction,
            logs,
            traces,
        } = bundle;

        let subject = Node {
            address: subject_address,
        };
        let tx_hash = transaction
            .hash
            .as_ref()
            .map(|h| h.to_string())
            .unwrap_or_else(|| "0x".to_string());
        let block_number = block
            .number
            .as_ref()
            .map(|n| u64::from(*n))
            .unwrap_or_default();
        let timestamp = dag::parse_block_timestamp(&block.timestamp);

        let dag = dag::build_dag(&transaction, &logs, &traces, timestamp);
        let edges: Vec<Edge> = dag
            .edges
            .iter()
            .map(|e| Edge {
                index: e.index,
                from: to_node(&e.from),
                to: to_node(&e.to),
                asset: to_asset(e.asset, self.metadata),
                raw_amount: e.amount as i128,
                timestamp: e.timestamp,
                source: to_source(&e.source),
            })
            .collect();

        Ok(TxContext {
            tx_hash,
            subject,
            block_number,
            timestamp,
            edges,
            logs,
            traces,
        })
    }
}
