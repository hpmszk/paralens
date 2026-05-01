//! L4 — Behavioral primitive detection (`docs/motifs.md`).
//!
//! Pure function over `ExecutionGraph` + aligned `Transfer` / `EnrichedTransfer` slices.
//! Entry point: [`detect_motifs`].

mod actor_set;
mod causal;
mod cluster_view;
mod detectors;
mod finalize;
mod l4_5;
mod round_trip;
pub mod types;

pub use actor_set::{build_actor_set, ActorSet};
pub use causal::CausalAdjacency;
pub use cluster_view::build_cluster_view;
pub use finalize::finalize_motifs;
pub use types::{
    AmbiguityReason, ClusterSpan, ClusterView, TopologySignature, TopologicalMotif, TransferIndex,
};

use std::collections::BTreeMap;

use crate::execution_graph::cluster::ClusterId;
use crate::execution_graph::ExecutionGraph;

use crate::motifs::detectors::detect_single_cluster;

/// Run all L4 phases (§7.0).
pub fn detect_motifs(graph: &ExecutionGraph, index: &TransferIndex<'_>) -> Vec<TopologicalMotif> {
    // debug_assert_l3(graph, index);

    let causal_adj = CausalAdjacency::build(graph);
    let root_eoa = index.root_eoa();

    let views: BTreeMap<ClusterId, _> = graph
        .clusters
        .iter()
        .map(|c| (c.id, build_cluster_view(c, index, root_eoa)))
        .collect();

    let mut motifs: Vec<TopologicalMotif> = graph
        .clusters
        .iter()
        .flat_map(|c| detect_single_cluster(c, &views[&c.id], &views, index, &causal_adj))
        .collect();

    for c in &graph.clusters {
        let covered = motifs
            .iter()
            .any(|m| m.span().all_clusters().contains(&c.id));
        debug_assert!(covered, "I4.3: cluster {:?} must have ≥1 motif after phase 3", c.id);
    }

    l4_5::run_l4_5_recovery(&mut motifs, graph, &views, &causal_adj, index);

    motifs.extend(round_trip::detect_round_trips(&views, index, &causal_adj));

    for c in &graph.clusters {
        let covered = motifs
            .iter()
            .any(|m| m.span().all_clusters().contains(&c.id));
        debug_assert!(
            covered,
            "I4.3: cluster {:?} must appear in ≥1 motif after full L4",
            c.id
        );
    }

    finalize_motifs(motifs)
}
