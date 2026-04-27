use super::*;

#[test]
fn selfdestruct_native_transfer_has_structural_metadata_only() {
    let caller = addr(8);
    let recipient = addr(9);
    let frames = vec![frame(0, CallType::SelfDestruct, caller, recipient, None)];
    let attr = attribution(frames, Vec::new());
    let transfers = vec![transfer(0, 0, None)];
    let enriched = enrich_ok(&transfers, &attr, None);
    assert_eq!(enriched[0].call_type, CallType::SelfDestruct);
    assert_eq!(enriched[0].caller, caller);
    assert_eq!(enriched[0].storage_owner, recipient);
    assert_eq!(enriched[0].sighash, None);
    assert_eq!(enriched[0].event_signature, None);
}
