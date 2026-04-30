use paralens::execution_graph::build_graph;

use crate::fixtures::{addr, attribution, call_trace, frame, transfer};
use paralens::reconstruction::AssetId;

#[test]
fn nested_selfdestruct_transfer_belongs_to_parent_cluster() {
    let frames = vec![frame(0, vec![]), frame(1, vec![0]), frame(2, vec![0, 0])];
    let attr = attribution(frames);

    let (t0, e0) = transfer(
        0,
        2,
        addr(50),
        addr(51),
        AssetId::NativeEth,
        addr(50),
    );
    let canonical = vec![t0];
    let enriched = vec![e0];
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 2);
    assert!(graph.clusters[1].transfer_refs.contains(&paralens::enrichment::TransferRef(0)));
}
