use alloy_primitives::{address, b256, U256};
use paralens_txn::reconstruction::attribution::{
    attribute_from_call_tree, reconcile_attributed_logs_to_receipt, validate_attribution, CallType,
};
use paralens_txn::reconstruction::trace_rpc::{
    synthesize_raw_traces, NormalizedCallFrame, NormalizedCallFrameLog,
};
use paralens_txn::reconstruction::RawLog;

fn root_with_child_log() -> NormalizedCallFrame {
    let emitter = address!("2000000000000000000000000000000000000000");
    NormalizedCallFrame {
        call_type: CallType::TopLevel,
        from: address!("1000000000000000000000000000000000000000"),
        to: Some(emitter),
        value: U256::ZERO,
        sighash: None,
        input: None,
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
            input: None,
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

#[test]
fn synthesized_traces_and_frames_share_identity_for_same_callee_fanout() {
    let root = address!("1000000000000000000000000000000000000000");
    let proxy = address!("2000000000000000000000000000000000000000");
    let impl_addr = address!("3000000000000000000000000000000000000000");
    let token = address!("4000000000000000000000000000000000000000");

    let child = |call_type, to, trace_marker| NormalizedCallFrame {
        call_type,
        from: proxy,
        to: Some(to),
        value: U256::ZERO,
        sighash: Some([trace_marker, 0, 0, 0]),
        input: None,
        gas: U256::ZERO,
        gas_used: U256::ZERO,
        error: None,
        revert_reason: None,
        logs: Vec::new(),
        calls: Vec::new(),
    };

    let root_frame = NormalizedCallFrame {
        call_type: CallType::TopLevel,
        from: root,
        to: Some(proxy),
        value: U256::ZERO,
        sighash: None,
        input: None,
        gas: U256::ZERO,
        gas_used: U256::ZERO,
        error: None,
        revert_reason: None,
        logs: Vec::new(),
        calls: vec![
            child(CallType::DelegateCall, impl_addr, 1),
            child(CallType::Call, token, 2),
            child(CallType::Call, token, 3),
        ],
    };

    let attr = attribute_from_call_tree(&root_frame);
    let traces = synthesize_raw_traces(&root_frame);

    assert_eq!(attr.frames.len(), traces.len());
    for (idx, (frame, trace)) in attr.frames.iter().zip(traces.iter()).enumerate() {
        assert_eq!(frame.frame_index, idx);
        assert_eq!(trace.frame_index as usize, idx);
        assert_eq!(frame.from, trace.from);
        assert_eq!(frame.to, trace.to.or(trace.created_address));
        assert_eq!(frame.trace_address, trace.trace_address);
    }
}
