use proptest::prelude::*;

use paralens::execution_graph::build_graph;
use paralens::execution_graph::causal::EdgeKind;

use crate::fixtures::{attribution, call_trace};
use crate::gen::arb_fixture;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn asset_handoff_edges_are_total((frames, canonical, enriched) in arb_fixture()) {
        let attr = attribution(frames);
        let trace = call_trace(&canonical, &enriched, &attr);
        let graph = build_graph(&enriched, &trace).expect("graph");

        for edge in &graph.edges {
            if let EdgeKind::AssetHandoff { asset, via } = edge.kind {
                let from = graph.clusters.iter().find(|cluster| cluster.id == edge.from).expect("from cluster");
                let to = graph.clusters.iter().find(|cluster| cluster.id == edge.to).expect("to cluster");
                prop_assert!(to.frame_span.0 > from.frame_span.0);

                let producer_ok = from.transfer_refs.iter().any(|r| {
                    canonical[r.0].asset == asset && canonical[r.0].to == via
                });
                let consumer_ok = to.transfer_refs.iter().any(|r| {
                    canonical[r.0].asset == asset && canonical[r.0].from == via
                });
                prop_assert!(producer_ok);
                prop_assert!(consumer_ok);
            }
        }
    }
}
