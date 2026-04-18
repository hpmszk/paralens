#![allow(dead_code)]
// WIP: cluster builder + `build_cluster` body; types match docs/execution_cluster.md.

use ahash::{HashSet};
use alloy_primitives::Address;

use crate::{Transfer, TransferRef, engine::AssetId};

/// A minimal grouping of transfers sharing the same EVM execution context.
///
/// Every transfer belongs to exactly one cluster. The union of all clusters
/// equals the full transfer set for a given transaction.
#[derive(Debug, Clone)]
pub struct ExecutionCluster {
    /// Monotonically increasing ID within a transaction.
    pub id: u32,

    /// The grouping key that defines cluster membership.
    pub key: ClusterKey,

    /// Ordered references into the transaction's transfer slice.
    pub transfers: Vec<TransferRef>,

    /// Deduplicated set of asset IDs touched by this cluster.
    pub assets: HashSet<AssetId>,

    /// All addresses participating in this cluster (senders, receivers, contracts).
    pub addresses: HashSet<Address>,

    /// (min_execution_index, max_execution_index) — inclusive span.
    pub execution_span: (u32, u32),

    // Whether this cluster represents economically meaningful activity.
    // pub kind: ClusterKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClusterKey {
    /// The call depth at which the emitting contract sits.
    pub host_trace_depth: u32,

    /// The contract that emitted these transfers (log target or trace target).
    pub emitting_contract: Address,

    // pub selector:
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClusterKind {
    /// Contains assets with bidirectional flow or multi-asset movement.
    Economic,
    /// Native ETH only, linear chain, no bidirectional exchange.
    /// Represents gas flows and protocol fees — exclude from primitive detection.
    NonEconomic,
}

const MAX_EXECUTION_GAP: u32 = 5;

pub fn build_clusters<T>(transfers: &[Transfer]) -> Vec<ExecutionCluster> {
    // Pass 1: bucket by structural key
    let mut buckets: std::collections::HashMap<ClusterKey, Vec<&Transfer>> = std::collections::HashMap::new();
    for t in transfers {
        let key = ClusterKey {
            host_trace_depth: t.host_trace_depth,
            emitting_contract: t.execution_caller,
        };
        buckets.entry(key).or_default().push(t);
    }

    let mut clusters = Vec::new();
    let mut next_id = 0;

    for (key, mut ts) in buckets {
        // Sort within bucket by execution_index
        ts.sort_by_key(|t| t.execution_index);

        // Pass 2: split on temporal gaps
        for group in split_on_gaps::<T>(&ts) {
            let cluster = materialize_cluster(next_id, key.clone(), group, transfers);
            clusters.push(cluster);
            next_id += 1;
        }
    }

    clusters.sort_by_key(|c| c.execution_span.0);
    dbg!(&clusters);
    clusters
}

fn split_on_gaps<'a,T>(ts: &[&'a Transfer]) -> Vec<Vec<&'a Transfer>> {
    let mut groups = Vec::new();
    let mut current:Vec<& 'a Transfer> = Vec::new();

    for &t in ts {
        if let Some(prev) = current.last() {
            if t.execution_index - prev.execution_index > MAX_EXECUTION_GAP {
                groups.push(std::mem::take(&mut current));
            }
        }
        current.push(t);
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

fn materialize_cluster(
    id: u32,
    key: ClusterKey,
    group: Vec<&Transfer>,
    _all_transfers: &[Transfer],
) -> ExecutionCluster {
    let refs = group.iter().map(|t| TransferRef(t.execution_index as usize)).collect();
    let assets = group.iter().map(|t| t.asset).collect();
    let addresses = group.iter().flat_map(|t| [t.from, t.to]).collect();
    let min_idx = group.iter().map(|t| t.execution_index).min().unwrap_or(0);
    let max_idx = group.iter().map(|t| t.execution_index).max().unwrap_or(0);
    // let kind = classify_kind(&group);

    ExecutionCluster { id, key, transfers: refs, assets, addresses, execution_span: (min_idx, max_idx) }
}

// fn classify_kind(transfers: &[&Transfer]) -> ClusterKind {
//     let all_native = transfers.iter().all(|t| t.asset == AssetId::NativeEth);
//     let linear = is_linear_chain(transfers);
//     let bidirectional = has_bidirectional_flow(transfers);
//     if all_native && linear && !bidirectional {
//         ClusterKind::NonEconomic
//     } else {
//         ClusterKind::Economic
//     }
// }