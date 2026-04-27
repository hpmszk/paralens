use alloy_primitives::{address, b256, U256};
use paralens::reconstruction::attribution::{
    attribute_from_call_tree, reconcile_attributed_logs_to_receipt, validate_attribution, CallType,
};
use paralens::reconstruction::trace_rpc::{NormalizedCallFrame, NormalizedCallFrameLog};
use paralens::reconstruction::RawLog;

fn root_with_child_log() -> NormalizedCallFrame {
    let emitter = address!("2000000000000000000000000000000000000000");
    NormalizedCallFrame {
        call_type: CallType::TopLevel,
        from: address!("1000000000000000000000000000000000000000"),
        to: Some(emitter),
        value: U256::ZERO,
        sighash: None,
        gas: U256::ZERO,
        gas_used: U256::ZERO,
        error: None,
        revert_reason: None,
        logs: Vec::new(),
        calls: vec![NormalizedCallFrame {
            call_type: CallType::Call,
            from: address!("1000000000000000000000000000000000000000"),
            to: Some(emitter),
            value: U256::from(7),
            sighash: None,
            gas: U256::ZERO,
            gas_used: U256::ZERO,
            error: None,
            revert_reason: None,
            calls: Vec::new(),
            logs: vec![NormalizedCallFrameLog {
                address: emitter,
                topics: vec![b256!(
                    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                )],
                data: vec![1, 2, 3],
                index: 9,
                position: 0,
            }],
        }],
    }
}

#[test]
fn call_tree_attribution_preserves_frame_and_log_order() {
    let attr = attribute_from_call_tree(&root_with_child_log());
    assert_eq!(attr.frames.len(), 2);
    assert_eq!(attr.attributed_logs.len(), 1);
    assert_eq!(attr.attributed_logs[0].frame_index, 1);
    assert_eq!(attr.attributed_transfers.len(), 1);
}

#[test]
fn reconcile_rewrites_provider_log_index_to_receipt_index() {
    let mut attr = attribute_from_call_tree(&root_with_child_log());
    let receipt = vec![RawLog {
        address: attr.attributed_logs[0].address,
        topics: attr.attributed_logs[0]
            .topics
            .iter()
            .map(|arg0| (*arg0).into())
            .collect(),
        data: attr.attributed_logs[0].data.clone(),
        log_index: 0,
    }];
    reconcile_attributed_logs_to_receipt(&mut attr, &receipt).unwrap();
    validate_attribution(&receipt, &attr).unwrap();
    assert_eq!(attr.attributed_logs[0].log_index, 0);
}
