pub mod call_trace;
pub mod causal;
pub mod cluster;
pub mod dag;
pub mod handoff;
pub mod partition;

use std::collections::BTreeSet;

use crate::enrichment::enriched_transfer::{EnrichedTransfer, TransferRef};

use self::call_trace::CallTrace;
use self::causal::CausalEdge;
use self::cluster::{Cluster, ClusterId};
use self::dag::validate_dag;
use self::handoff::build_asset_handoff_edges;
use self::partition::partition_clusters;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionGraph {
    pub clusters: Vec<Cluster>,
    pub edges: Vec<CausalEdge>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("DAG cycle detected through clusters: {path:?}")]
    CycleDetected { path: Vec<ClusterId> },
    #[error("Partition violated: transfers not assigned: {unassigned:?}")]
    PartitionViolated { unassigned: Vec<TransferRef> },
    #[error("AssetHandoff edge totality violated: {edge:?}")]
    EdgeTotalityViolated { edge: CausalEdge },
    #[error("Invalid input: {reason}")]
    InvalidInput { reason: String },
}

pub fn build_graph(
    transfers: &[EnrichedTransfer],
    trace: &CallTrace<'_>,
) -> Result<ExecutionGraph, GraphError> {
    if transfers.len() != trace.enriched.len() {
        return Err(GraphError::InvalidInput {
            reason: "build_graph transfers must be the same slice used by CallTrace".to_string(),
        });
    }

    let mut clusters = partition_clusters(trace)?;
    let mut edges = partition::build_frame_contains_edges(&clusters);
    edges.extend(build_asset_handoff_edges(&clusters, trace.canonical));
    edges.sort();
    edges.dedup();

    validate_partition(&clusters, transfers.len())?;
    validate_handoff_totality(&clusters, &edges, trace.canonical)?;
    validate_dag(&clusters, &edges)?;

    clusters.sort_by_key(|cluster| cluster.id);
    Ok(ExecutionGraph { clusters, edges })
}

fn validate_partition(clusters: &[Cluster], transfer_len: usize) -> Result<(), GraphError> {
    let mut assigned = BTreeSet::new();
    for cluster in clusters {
        for transfer_ref in &cluster.transfer_refs {
            assigned.insert(transfer_ref.0);
        }
    }

    let unassigned: Vec<TransferRef> = (0..transfer_len)
        .filter(|idx| !assigned.contains(idx))
        .map(|idx| TransferRef(idx))
        .collect();
    if !unassigned.is_empty() {
        return Err(GraphError::PartitionViolated { unassigned });
    }
    Ok(())
}

fn validate_handoff_totality(
    clusters: &[Cluster],
    edges: &[CausalEdge],
    canonical: &[crate::reconstruction::Transfer],
) -> Result<(), GraphError> {
    use crate::execution_graph::causal::EdgeKind;

    for edge in edges {
        if let EdgeKind::AssetHandoff { asset, via } = edge.kind {
            let from_cluster = clusters.iter().find(|cluster| cluster.id == edge.from);
            let to_cluster = clusters.iter().find(|cluster| cluster.id == edge.to);
            let Some(from_cluster) = from_cluster else {
                return Err(GraphError::EdgeTotalityViolated { edge: edge.clone() });
            };
            let Some(to_cluster) = to_cluster else {
                return Err(GraphError::EdgeTotalityViolated { edge: edge.clone() });
            };

            let producer_ok = from_cluster.transfer_refs.iter().any(|transfer_ref| {
                let transfer = &canonical[transfer_ref.0];
                transfer.asset == asset && transfer.to == via
            });
            let consumer_ok = to_cluster.transfer_refs.iter().any(|transfer_ref| {
                let transfer = &canonical[transfer_ref.0];
                transfer.asset == asset && transfer.from == via
            });
            let temporal_ok = to_cluster.frame_span.0 > from_cluster.frame_span.0;

            if !(producer_ok && consumer_ok && temporal_ok) {
                return Err(GraphError::EdgeTotalityViolated { edge: edge.clone() });
            }
        }
    }

    Ok(())
}
