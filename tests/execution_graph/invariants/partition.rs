use proptest::prelude::*;

use paralens::execution_graph::build_graph;

use crate::fixtures::{attribution, call_trace};
use crate::gen::arb_fixture;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn transfer_partition_is_total_and_disjoint((frames, canonical, enriched) in arb_fixture()) {
        let attr = attribution(frames);
        let trace = call_trace(&canonical, &enriched, &attr);
        let graph = build_graph(&enriched, &trace).expect("graph");

        let mut seen = std::collections::BTreeSet::new();
        for cluster in &graph.clusters {
            for transfer_ref in &cluster.transfer_refs {
                prop_assert!(seen.insert(transfer_ref.0));
            }
        }

        let expected: std::collections::BTreeSet<_> = (0..enriched.len()).collect();
        prop_assert_eq!(seen, expected);
    }
}
