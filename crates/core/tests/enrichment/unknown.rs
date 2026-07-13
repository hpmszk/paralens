use super::*;

#[test]
fn unknown_protocol_emits_empty_hints() {
    let frames = vec![frame(0, CallType::Call, addr(1), addr(99), None)];
    let attr = attribution(frames, Vec::new());
    let transfers = vec![transfer(0, 0, None)];
    let enriched = enrich_ok(&transfers, &attr, None);
    assert!(format!("{:?}", enriched[0].hints).contains("inner: []"));
}
