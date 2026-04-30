use std::collections::BTreeSet;

use crate::enrichment::enriched_transfer::TransferRef;
use crate::execution_graph::call_trace::CallTrace;
use crate::execution_graph::causal::{CausalEdge, EdgeKind};
use crate::execution_graph::cluster::{Cluster, ClusterId, TracePath};
use crate::execution_graph::GraphError;

#[derive(Debug, Clone)]
struct ClusterWindow {
    start: usize,
    end: usize,
    trace_path_prefix: TracePath,
}

pub fn partition_clusters(trace: &CallTrace<'_>) -> Result<Vec<Cluster>, GraphError> {
    let frames = &trace.attribution.frames;
    if frames.is_empty() {
        return Err(GraphError::InvalidInput {
            reason: "attribution has no frames".to_string(),
        });
    }
    // dbg!(&frames);
    let paths: Vec<TracePath> = frames
        .iter()
        .map(|frame| TracePath(frame.trace_address.clone()))
        .collect();
    // dbg!(&paths);
    let mut windows = Vec::new();
    let mut start = 0usize;
    let mut current_cluster_entry_depth = paths[0].depth();

    for idx in 0..(paths.len() - 1) {
        let current = &paths[idx];
        let next = &paths[idx + 1];

        let rule_c = next.depth() == 1;
        let rule_b = next.depth() < current_cluster_entry_depth;
        let rule_a = !current.is_prefix_related(next);

        if rule_c || rule_b || rule_a {
            windows.push(ClusterWindow {
                start,
                end: idx + 1,
                trace_path_prefix: paths[start].clone(),
            });
            start = idx + 1;
            current_cluster_entry_depth = next.depth();
        }
    }

    windows.push(ClusterWindow {
        start,
        end: paths.len(),
        trace_path_prefix: paths[start].clone(),
    });

    let mut clusters: Vec<Cluster> = windows
        .into_iter()
        .enumerate()
        .map(|(idx, window)| Cluster {
            id: ClusterId(idx as u32),
            trace_path_prefix: window.trace_path_prefix,
            frame_span: (window.start, window.end),
            transfer_refs: Vec::new(),
            participating_addresses: BTreeSet::new(),
        })
        .collect();

    for (idx, enriched) in trace.enriched.iter().enumerate() {
        let transfer_ref = TransferRef(idx);
        let cluster = clusters
            .iter_mut()
            .find(|cluster| {
                cluster.frame_span.0 <= enriched.frame_index && enriched.frame_index < cluster.frame_span.1
            })
            .ok_or_else(|| GraphError::PartitionViolated {
                unassigned: vec![transfer_ref],
            })?;
        cluster.transfer_refs.push(transfer_ref);
    }

    for cluster in &mut clusters {
        cluster.transfer_refs.sort();
        for transfer_ref in &cluster.transfer_refs {
            let enriched = &trace.enriched[transfer_ref.0];
            let canonical = &trace.canonical[transfer_ref.0];
            cluster.participating_addresses.insert(enriched.storage_owner);
            cluster.participating_addresses.insert(canonical.from);
            cluster.participating_addresses.insert(canonical.to);
        }
    }

    Ok(clusters)
}

pub fn build_frame_contains_edges(clusters: &[Cluster]) -> Vec<CausalEdge> {
    let mut edges = BTreeSet::new();
    for from in clusters {
        for to in clusters {
            if from.id == to.id {
                continue;
            }
            if from
                .trace_path_prefix
                .direct_child_extension(&to.trace_path_prefix)
                .is_some()
            {
                edges.insert(CausalEdge {
                    from: from.id,
                    to: to.id,
                    kind: EdgeKind::FrameContains,
                });
            }
        }
    }
    edges.into_iter().collect()
}
