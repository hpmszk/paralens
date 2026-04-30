use proptest::prelude::*;

use paralens::execution_graph::build_graph;

use crate::fixtures::{attribution, call_trace};
use crate::gen::arb_fixture;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn frame_spans_are_contiguous((frames, canonical, enriched) in arb_fixture()) {
        let frame_len = frames.len();
        let attr = attribution(frames);
        let trace = call_trace(&canonical, &enriched, &attr);
        let graph = build_graph(&enriched, &trace).expect("graph");

        let mut coverage = vec![false; frame_len];
        for cluster in &graph.clusters {
            prop_assert!(cluster.frame_span.0 <= cluster.frame_span.1);
            for idx in cluster.frame_span.0..cluster.frame_span.1 {
                prop_assert!(!coverage[idx]);
                coverage[idx] = true;
            }
        }

        prop_assert!(coverage.into_iter().all(|covered| covered));
    }
}
