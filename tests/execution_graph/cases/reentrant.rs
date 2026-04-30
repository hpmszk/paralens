use paralens::execution_graph::build_graph;
use paralens::execution_graph::causal::EdgeKind;

use crate::fixtures::{addr, attribution, call_trace, frame, transfer};
use paralens::reconstruction::AssetId;

#[test]
fn reentrant_a_b_a_is_two_clusters_and_no_handoff() {
    let frames = vec![
        frame(0, vec![]),
        frame(1, vec![0]),
        frame(2, vec![0, 0]),
        frame(3, vec![0, 0, 0]),
    ];
    let attr = attribution(frames);

    let (t0, e0) = transfer(0, 1, addr(10), addr(20), AssetId::Erc20(addr(1)), addr(20));
    let (t1, e1) = transfer(1, 3, addr(20), addr(30), AssetId::Erc20(addr(1)), addr(20));
    let canonical = vec![t0, t1];
    let enriched = vec![e0, e1];
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 2);
    assert_eq!(graph.clusters[1].frame_span, (1, 4));
    assert_eq!(graph.clusters[1].transfer_refs.len(), 2);
    assert_eq!(
        graph
            .edges
            .iter()
            .filter(|edge| matches!(edge.kind, EdgeKind::AssetHandoff { .. }))
            .count(),
        0
    );
}
