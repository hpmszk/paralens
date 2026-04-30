use proptest::prelude::*;

use paralens::execution_graph::build_graph;
use paralens::execution_graph::GraphError;

use crate::fixtures::{attribution, call_trace};
use crate::gen::arb_fixture;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn graph_is_acyclic((frames, canonical, enriched) in arb_fixture()) {
        let attr = attribution(frames);
        let trace = call_trace(&canonical, &enriched, &attr);
        let result = build_graph(&enriched, &trace);
        match result {
            Ok(_) => {}
            Err(GraphError::CycleDetected { .. }) => prop_assert!(false, "cycle detected"),
            Err(other) => prop_assert!(false, "unexpected error: {other:?}"),
        }
    }
}
