use std::collections::BTreeMap;

use crate::execution_graph::causal::CausalEdge;
use crate::execution_graph::cluster::{Cluster, ClusterId};
use crate::execution_graph::GraphError;

pub fn validate_dag(clusters: &[Cluster], edges: &[CausalEdge]) -> Result<(), GraphError> {
    let mut in_degree: BTreeMap<ClusterId, usize> = clusters.iter().map(|c| (c.id, 0)).collect();
    let mut adj: BTreeMap<ClusterId, Vec<ClusterId>> = BTreeMap::new();

    for edge in edges {
        *in_degree.entry(edge.to).or_insert(0) += 1;
        adj.entry(edge.from).or_default().push(edge.to);
    }

    let mut queue: Vec<ClusterId> = in_degree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(id, _)| *id)
        .collect();
    queue.sort();

    let mut visited = 0usize;
    while let Some(node) = queue.pop() {
        visited += 1;
        if let Some(neighbors) = adj.get(&node) {
            for next in neighbors {
                if let Some(degree) = in_degree.get_mut(next) {
                    *degree -= 1;
                    if *degree == 0 {
                        queue.push(*next);
                    }
                }
            }
        }
    }

    if visited != clusters.len() {
        let path: Vec<ClusterId> = in_degree
            .into_iter()
            .filter_map(|(id, degree)| if degree > 0 { Some(id) } else { None })
            .collect();
        return Err(GraphError::CycleDetected { path });
    }

    Ok(())
}
