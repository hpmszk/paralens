use paralens::execution_graph::build_graph;
use paralens::execution_graph::causal::EdgeKind;
use paralens::execution_graph::cluster::ClusterId;

use crate::fixtures::{addr, attribution, call_trace, frame, transfer};
use paralens::reconstruction::AssetId;

#[test]
fn flashloan_and_act_has_three_clusters_and_one_handoff() {
    let frames = vec![
        frame(0, vec![]),
        frame(1, vec![0]),
        frame(2, vec![0, 0]),
        frame(3, vec![0, 0, 0]),
        frame(4, vec![0, 1]),
    ];
    let attr = attribution(frames);

    let borrower = addr(77);
    let vault = addr(88);
    let asset = AssetId::Erc20(addr(99));
    let (t0, e0) = transfer(0, 1, vault, borrower, asset, vault);
    let (t1, e1) = transfer(1, 4, borrower, vault, asset, vault);

    let canonical = vec![t0, t1];
    let enriched = vec![e0, e1];
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 3);
    let frame_contains: Vec<_> = graph
        .edges
        .iter()
        .filter(|edge| matches!(edge.kind, EdgeKind::FrameContains))
        .map(|edge| (edge.from, edge.to))
        .collect();
    assert!(frame_contains.contains(&(ClusterId(0), ClusterId(1))));
    assert!(frame_contains.contains(&(ClusterId(1), ClusterId(2))));

    let handoffs: Vec<_> = graph
        .edges
        .iter()
        .filter(|edge| matches!(edge.kind, EdgeKind::AssetHandoff { .. }))
        .collect();
    assert_eq!(handoffs.len(), 1);
    assert_eq!(handoffs[0].from, ClusterId(1));
    assert_eq!(handoffs[0].to, ClusterId(2));
}
