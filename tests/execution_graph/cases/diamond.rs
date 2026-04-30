use paralens::execution_graph::build_graph;

use crate::fixtures::{addr, attribution, call_trace, frame, transfer};
use paralens::reconstruction::AssetId;

#[test]
fn diamond_proxy_address_participates_in_both_non_root_clusters() {
    let proxy = addr(42);
    let frames = vec![
        frame(0, vec![]),
        frame(1, vec![0]),
        frame(2, vec![0, 0]),
        frame(3, vec![1]),
        frame(4, vec![1, 0]),
    ];
    let attr = attribution(frames);
    let (t0, e0) = transfer(0, 1, addr(5), addr(6), AssetId::Erc20(addr(7)), proxy);
    let (t1, e1) = transfer(1, 4, addr(6), addr(5), AssetId::Erc20(addr(8)), proxy);
    let canonical = vec![t0, t1];
    let enriched = vec![e0, e1];
    let trace = call_trace(&canonical, &enriched, &attr);
    let graph = build_graph(&enriched, &trace).expect("graph");

    assert_eq!(graph.clusters.len(), 3);
    assert!(graph.clusters[1].participating_addresses.contains(&proxy));
    assert!(graph.clusters[2].participating_addresses.contains(&proxy));
}
