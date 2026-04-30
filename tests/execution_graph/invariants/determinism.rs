use proptest::prelude::*;

use paralens::execution_graph::build_graph;

use crate::fixtures::{attribution, call_trace};
use crate::gen::arb_fixture;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn graph_build_is_deterministic((frames, canonical, enriched) in arb_fixture()) {
        let attr = attribution(frames);
        let trace = call_trace(&canonical, &enriched, &attr);
        let first = build_graph(&enriched, &trace).expect("first");
        let second = build_graph(&enriched, &trace).expect("second");
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(format!("{first:?}"), format!("{second:?}"));
    }
}
