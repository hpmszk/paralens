use paralens::execution_graph::build_graph;

use crate::fixtures::{attribution, call_trace, frame};

#[test]
fn zero_transfer_frames_still_create_valid_clusters() {
    let frames = vec![frame(0, vec![]), frame(1, vec![0]), frame(2, vec![1])];
    let attr = attribution(frames);
    let canonical = Vec::new();
    let enriched = Vec::new();
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 3);
    assert!(graph.clusters.iter().all(|cluster| cluster.transfer_refs.is_empty()));
    assert!(graph
        .clusters
        .iter()
        .all(|cluster| cluster.participating_addresses.is_empty()));
}
