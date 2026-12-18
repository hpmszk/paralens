use std::collections::BTreeMap;

use super::*;
use paralens_txn::enrichment::FixedBytecodeIndex;

#[test]
fn bytecode_collision_keeps_one_hint_per_kind() {
    let owner = addr(55);
    let frames = vec![frame(0, CallType::Call, addr(1), owner, None)];
    let attr = attribution(frames, Vec::new());
    let transfers = vec![transfer(0, 0, None)];
    let mut table = BTreeMap::new();
    table.insert(
        owner,
        vec![
            (ProtocolKind::UniswapV2, 7_000),
            (ProtocolKind::UniswapV2, 9_000),
            (ProtocolKind::UniswapV3, 8_000),
        ],
    );
    let bytecode = FixedBytecodeIndex::new(table);
    let enriched = enrich_ok(&transfers, &attr, Some(&bytecode));
    let rendered = format!("{:?}", enriched[0].hints);
    assert_eq!(rendered.matches("UniswapV2").count(), 1);
    assert_eq!(rendered.matches("UniswapV3").count(), 1);
    assert!(rendered.contains("confidence: 0.9"));
}
