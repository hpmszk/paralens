use paralens::execution_graph::build_graph;

use crate::fixtures::{addr, attribution, call_trace, frame, transfer};
use paralens::reconstruction::AssetId;

#[test]
fn reverted_subcall_stays_in_parent_cluster_span() {
    let frames = vec![
        frame(0, vec![]),
        frame(1, vec![0]),
        frame(2, vec![0, 0]),
        frame(3, vec![0, 1]),
    ];
    let attr = attribution(frames);

    let (t0, e0) = transfer(0, 1, addr(10), addr(20), AssetId::Erc20(addr(1)), addr(20));
    let (t1, e1) = transfer(1, 3, addr(10), addr(21), AssetId::Erc20(addr(1)), addr(21));
    let canonical = vec![t0, t1];
    let enriched = vec![e0, e1];
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 3);
    assert_eq!(graph.clusters[1].frame_span, (1, 3));
    assert_eq!(graph.clusters[2].frame_span, (3, 4));
}
