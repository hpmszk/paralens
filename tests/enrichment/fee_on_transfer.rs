use super::*;

#[test]
fn fee_on_transfer_amounts_are_not_corrected_by_l2() {
    let frames = vec![frame(
        0,
        CallType::Call,
        addr(1),
        addr(2),
        Some([0xa9, 0x05, 0x9c, 0xbb]),
    )];
    let attr = attribution(frames, Vec::new());
    let mut tx = transfer(0, 0, None);
    tx.amount = U256::from(99u64);
    let enriched = enrich_ok(&[tx], &attr, None);
    assert_eq!(enriched[0].transfer_ref.0, 0);
    assert_eq!(enriched[0].sighash, Some([0xa9, 0x05, 0x9c, 0xbb]));
}
