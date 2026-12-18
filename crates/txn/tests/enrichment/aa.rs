use alloy_primitives::address;

use super::*;

#[test]
fn eip_4337_entrypoint_emits_static_registry_hint() {
    let entrypoint = address!("5FF137D4b0FDCD49DcA30c7CF57E578a026d2789");
    let frames = vec![frame(0, CallType::Call, addr(1), entrypoint, None)];
    let attr = attribution(frames, Vec::new());
    let transfers = vec![transfer(0, 0, None)];
    let enriched = enrich_ok(&transfers, &attr, None);
    let rendered = format!("{:?}", enriched[0].hints);
    assert!(rendered.contains("Erc4337EntryPoint"));
    assert!(rendered.contains("confidence: 1.0"));
}
