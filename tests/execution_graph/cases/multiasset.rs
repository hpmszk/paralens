use paralens::execution_graph::build_graph;

use crate::fixtures::{addr, attribution, call_trace, frame, transfer};
use paralens::reconstruction::AssetId;

#[test]
fn multiasset_single_frame_stays_in_one_non_root_cluster() {
    let frames = vec![frame(0, vec![]), frame(1, vec![0])];
    let attr = attribution(frames);

    let (t0, e0) = transfer(0, 1, addr(1), addr(2), AssetId::Erc20(addr(11)), addr(9));
    let (t1, e1) = transfer(1, 1, addr(2), addr(3), AssetId::Erc20(addr(12)), addr(9));
    let (t2, e2) = transfer(2, 1, addr(3), addr(1), AssetId::Erc20(addr(13)), addr(9));
    let canonical = vec![t0, t1, t2];
    let enriched = vec![e0, e1, e2];
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 2);
    assert_eq!(graph.clusters[1].transfer_refs.len(), 3);
}
