use alloy_primitives::{Address, U256};
use paralens_txn::reconstruction::attribution::{attribute_from_call_tree, CallType};
use paralens_txn::reconstruction::trace_rpc::{
    synthesize_raw_traces, NormalizedCallFrame, NormalizedCallFrameLog,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
struct TestNode {
    seed: u8,
    children: Vec<TestNode>,
}

fn tree_strategy() -> impl Strategy<Value = TestNode> {
    any::<u8>()
        .prop_map(|seed| TestNode {
            seed,
            children: Vec::new(),
        })
        .prop_recursive(4, 64, 3, |inner| {
            (any::<u8>(), prop::collection::vec(inner, 0..3))
                .prop_map(|(seed, children)| TestNode { seed, children })
        })
}

fn addr(seed: u8) -> Address {
    let mut raw = [0u8; 20];
    raw[19] = seed;
    Address::from(raw)
}

fn call_type(seed: u8) -> CallType {
    match seed % 4 {
        0 => CallType::Call,
        1 => CallType::StaticCall,
        2 => CallType::DelegateCall,
        _ => CallType::CallCode,
    }
}

fn frame_from_node(node: &TestNode, is_root: bool, log_index: &mut u32) -> NormalizedCallFrame {
    let kind = if is_root {
        CallType::TopLevel
    } else {
        call_type(node.seed)
    };
    let current_log_index = *log_index;
    *log_index = log_index.saturating_add(1);

    NormalizedCallFrame {
        call_type: kind,
        from: addr(node.seed),
        to: Some(addr(node.seed.wrapping_add(1))),
        value: U256::ZERO,
        sighash: Some([node.seed, 0, 0, 0]),
        input: None,
        gas: U256::ZERO,
        gas_used: U256::ZERO,
        error: None,
        revert_reason: None,
        calls: node
            .children
            .iter()
            .map(|child| frame_from_node(child, false, log_index))
            .collect(),
        logs: vec![NormalizedCallFrameLog {
            address: addr(node.seed.wrapping_add(2)),
            topics: Vec::new(),
            data: Vec::new(),
            index: current_log_index,
            position: 0,
        }],
    }
}

proptest! {
    #[test]
    fn call_tree_projections_share_canonical_frame_identity(tree in tree_strategy()) {
        let mut log_index = 0;
        let root = frame_from_node(&tree, true, &mut log_index);
        let attribution = attribute_from_call_tree(&root);
        let traces = synthesize_raw_traces(&root);

        prop_assert_eq!(attribution.frames.len(), traces.len());
        for (idx, (frame, trace)) in attribution.frames.iter().zip(traces.iter()).enumerate() {
            prop_assert_eq!(frame.frame_index, idx);
            prop_assert_eq!(trace.frame_index as usize, idx);
            prop_assert_eq!(frame.from, trace.from);
            prop_assert_eq!(frame.to, trace.to.or(trace.created_address));
            prop_assert_eq!(&frame.trace_address, &trace.trace_address);
            if let Some(parent_index) = frame.parent_index {
                prop_assert!(parent_index < idx);
            }
        }

        for log in &attribution.attributed_logs {
            prop_assert!(log.frame_index < attribution.frames.len());
        }
    }
}
