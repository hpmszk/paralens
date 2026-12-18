use std::collections::BTreeMap;

use proptest::prelude::*;

use super::*;
use paralens_txn::enrichment::FixedBytecodeIndex;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn hint_confidence_is_clamped(score in 0u16..=u16::MAX) {
        let owner = addr(77);
        let frames = vec![frame(0, CallType::Call, addr(1), owner, None)];
        let attr = attribution(frames, Vec::new());
        let transfers = vec![transfer(0, 0, None)];
        let mut table = BTreeMap::new();
        table.insert(owner, vec![(ProtocolKind::UniswapV2, score)]);
        let bytecode = FixedBytecodeIndex::new(table);
        let enriched = enrich_ok(&transfers, &attr, Some(&bytecode));
        let rendered = format!("{:?}", enriched[0].hints);
        for confidence in confidences_from_debug(&rendered) {
            prop_assert!((0.0..=1.0).contains(&confidence));
        }
    }
}

fn confidences_from_debug(rendered: &str) -> Vec<f32> {
    rendered
        .split("confidence: ")
        .skip(1)
        .filter_map(|tail| {
            let value = tail
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
                .next()?;
            value.parse().ok()
        })
        .collect()
}
