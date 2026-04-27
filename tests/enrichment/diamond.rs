use super::*;

#[test]
fn diamond_delegatecall_uses_proxy_as_storage_owner() {
    let proxy = addr(0xaa);
    let facet_a = addr(0xbb);
    let facet_b = addr(0xcc);
    let frames = vec![
        frame(0, CallType::Call, addr(1), proxy, None),
        frame(1, CallType::DelegateCall, proxy, facet_a, None),
        frame(2, CallType::DelegateCall, proxy, facet_b, None),
    ];
    let attr = attribution(frames, Vec::new());
    let transfers = vec![transfer(0, 1, None), transfer(1, 2, None)];
    let enriched = enrich_ok(&transfers, &attr, None);
    assert_eq!(enriched[0].storage_owner, proxy);
    assert_eq!(enriched[1].storage_owner, proxy);
}
