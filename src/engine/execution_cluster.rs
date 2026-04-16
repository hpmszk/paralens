#![allow(dead_code)]
// WIP: cluster builder + `build_cluster` body; types match docs/execution_cluster.md.

use ahash::HashSet;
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

    /// Whether this cluster represents economically meaningful activity.
    pub kind: ClusterKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClusterKey {
    /// The call depth at which the emitting contract sits.
    pub host_trace_depth: u32,

    /// The contract that emitted these transfers (log target or trace target).
    pub primary_contract: Address,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClusterKind {
    /// Contains assets with bidirectional flow or multi-asset movement.
    Economic,
    /// Native ETH only, linear chain, no bidirectional exchange.
    /// Represents gas flows and protocol fees — exclude from primitive detection.
    NonEconomic,
}

pub fn build_cluster(_transfers: &[Transfer]) {}