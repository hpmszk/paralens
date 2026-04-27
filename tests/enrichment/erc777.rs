use super::*;

#[test]
fn erc777_reentrant_hooks_keep_distinct_frame_indices() {
    let token = addr(9);
    let frames = vec![
        frame(0, CallType::Call, addr(1), token, None),
        frame(1, CallType::Call, token, addr(7), None),
    ];
    let logs = vec![
        log(0, 0, token, UNISWAP_V2_SWAP_TOPIC0),
        log(1, 1, token, UNISWAP_V2_SWAP_TOPIC0),
    ];
    let attr = attribution(frames, logs);
    let transfers = vec![transfer(0, 0, Some(0)), transfer(1, 1, Some(1))];
    let enriched = enrich_ok(&transfers, &attr, None);
    assert_eq!(enriched.len(), 2);
    assert_ne!(enriched[0].frame_index, enriched[1].frame_index);
}
