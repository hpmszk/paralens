use alloy_primitives::{Address, B256, U256};
use paralens::attribution::{
    attribute_from_call_tree, validate_attribution, AttributedTransaction, AttributionError,
    CallType, DataQuality, ExecutionFrame,
};
use paralens::engine::RawLog;
use paralens::tracing::schema::{JsonRpcEnvelope, RpcCallFrame};
use paralens::tracing::{normalize_call_frame, NormalizedCallFrame, NormalizedCallFrameLog};

fn addr(byte: u8) -> Address {
    Address::from([byte; 20])
}

fn topic(byte: u8) -> B256 {
    B256::from([byte; 32])
}

fn frame(call_type: CallType, from: Address, to: Option<Address>) -> NormalizedCallFrame {
    NormalizedCallFrame {
        call_type,
        from,
        to,
        value: U256::ZERO,
        gas: U256::ZERO,
        gas_used: U256::ZERO,
        error: None,
        revert_reason: None,
        calls: Vec::new(),
        logs: Vec::new(),
    }
}

fn raw_log(address: Address, log_index: u32) -> RawLog {
    RawLog {
        address,
        topics: vec![[0u8; 32], [1u8; 32], [2u8; 32]],
        data: U256::from(1u8).to_be_bytes::<32>().to_vec(),
        log_index,
    }
}

#[test]
fn parse_fixture_decodes_full_tree() {
    let fixture = include_str!("fixtures/attribution/0x897984b6_withlog.fixture");
    let envelope: JsonRpcEnvelope<RpcCallFrame> = serde_json::from_str(fixture).unwrap();
    let root = normalize_call_frame(envelope.into_result());
    let attr = attribute_from_call_tree(&root);

    assert!(attr.frames.len() > 10);
    assert!(attr.attributed_logs.len() > 10);
    assert_eq!(attr.attributed_logs[0].log_index, 0);
}

#[test]
fn flatten_dfs_preorder_indices() {
    let mut root = frame(CallType::TopLevel, addr(1), Some(addr(2)));
    let mut left = frame(CallType::Call, addr(2), Some(addr(3)));
    left.calls.push(frame(CallType::Call, addr(3), Some(addr(4))));
    root.calls.push(left);
    root.calls.push(frame(CallType::StaticCall, addr(2), Some(addr(5))));

    let attr = attribute_from_call_tree(&root);
    assert_eq!(attr.frames.len(), 4);
    assert_eq!(attr.frames[0].parent_index, None);
    assert_eq!(attr.frames[1].parent_index, Some(0));
    assert_eq!(attr.frames[2].parent_index, Some(1));
    assert_eq!(attr.frames[3].parent_index, Some(0));
}

#[test]
fn attribute_emits_logs_in_evm_order() {
    let mut root = frame(CallType::TopLevel, addr(1), Some(addr(2)));
    root.logs.push(NormalizedCallFrameLog {
        address: addr(2),
        topics: vec![topic(1)],
        data: vec![],
        index: 0,
        position: 0,
    });
    root.calls.push({
        let mut child = frame(CallType::Call, addr(2), Some(addr(3)));
        child.logs.push(NormalizedCallFrameLog {
            address: addr(3),
            topics: vec![topic(2)],
            data: vec![],
            index: 1,
            position: 0,
        });
        child
    });
    root.logs.push(NormalizedCallFrameLog {
        address: addr(2),
        topics: vec![topic(3)],
        data: vec![],
        index: 2,
        position: 1,
    });

    let attr = attribute_from_call_tree(&root);
    let order: Vec<u32> = attr.attributed_logs.iter().map(|log| log.log_index).collect();
    assert_eq!(order, vec![0, 1, 2]);
}

#[test]
fn validate_invariant_log_count_mismatch() {
    let root = frame(CallType::TopLevel, addr(1), Some(addr(2)));
    let attr = attribute_from_call_tree(&root);
    let err = validate_attribution(&[raw_log(addr(2), 0)], &attr).unwrap_err();
    assert_eq!(
        err,
        AttributionError::LogCountMismatch {
            attributed: 0,
            receipt: 1
        }
    );
}

#[test]
fn validate_invariant_delegatecall_address() {
    let attr = AttributedTransaction {
        tx_hash: B256::ZERO,
        provider_id: paralens::ProviderId::Custom("test".to_string()),
        frames: vec![ExecutionFrame {
            frame_index: 0,
            parent_index: None,
            depth: 1,
            call_type: CallType::DelegateCall,
            from: addr(1),
            to: Some(addr(2)),
            value: U256::ZERO,
            gas_used: 0,
            error: None,
        }],
        attributed_logs: vec![paralens::AttributedLog {
            log_index: 0,
            frame_index: 0,
            address: addr(9),
            topics: vec![],
            data: vec![],
        }],
        attributed_transfers: vec![],
        data_quality: DataQuality::Canonical,
    };
    assert_eq!(
        validate_attribution(&[raw_log(addr(9), 0)], &attr).unwrap_err(),
        AttributionError::DelegatecallAddressMismatch { at: 0 }
    );
}

#[test]
fn validate_invariant_create_address() {
    let attr = AttributedTransaction {
        tx_hash: B256::ZERO,
        provider_id: paralens::ProviderId::Custom("test".to_string()),
        frames: vec![ExecutionFrame {
            frame_index: 0,
            parent_index: None,
            depth: 1,
            call_type: CallType::Create2,
            from: addr(1),
            to: Some(addr(2)),
            value: U256::ZERO,
            gas_used: 0,
            error: None,
        }],
        attributed_logs: vec![paralens::AttributedLog {
            log_index: 0,
            frame_index: 0,
            address: addr(3),
            topics: vec![],
            data: vec![],
        }],
        attributed_transfers: vec![],
        data_quality: DataQuality::Canonical,
    };
    assert_eq!(
        validate_attribution(&[raw_log(addr(3), 0)], &attr).unwrap_err(),
        AttributionError::CreateAddressMismatch { at: 0 }
    );
}
