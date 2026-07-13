use crate::reconstruction::attribution::{CallType, ExecutionFrame};
use crate::reconstruction::boundary::RawTrace;
use crate::reconstruction::trace_rpc::NormalizedCallFrame;

#[must_use]
pub fn synthesize_raw_traces(root: &NormalizedCallFrame) -> Vec<RawTrace> {
    project_call_tree(root).1
}

#[must_use]
pub fn project_call_tree(root: &NormalizedCallFrame) -> (Vec<ExecutionFrame>, Vec<RawTrace>) {
    let mut frames = Vec::new();
    let mut traces = Vec::new();
    push_projection(root, None, 1, Vec::new(), 0, &mut frames, &mut traces);
    debug_assert_eq!(frames.len(), traces.len());
    (frames, traces)
}

fn push_projection(
    frame: &NormalizedCallFrame,
    parent_index: Option<usize>,
    depth: u16,
    trace_address: Vec<u32>,
    child_ordinal: u32,
    frames: &mut Vec<ExecutionFrame>,
    traces: &mut Vec<RawTrace>,
) {
    let frame_index = frames.len();
    frames.push(ExecutionFrame {
        frame_index,
        parent_index,
        trace_address: trace_address.clone(),
        child_ordinal,
        depth,
        call_type: frame.call_type,
        from: frame.from,
        to: frame.to,
        value: frame.value,
        sighash: frame.sighash,
        gas_used: frame.gas_used.to::<u64>(),
        error: frame.error.clone(),
    });
    traces.push(RawTrace {
        frame_index: frame_index.min(u32::MAX as usize) as u32,
        from: frame.from,
        to: frame.to,
        value: frame.value,
        trace_address: trace_address.clone(),
        error: frame.error.clone(),
        trace_type: Some(trace_type(frame.call_type).to_string()),
        call_type: call_type(frame.call_type).map(str::to_string),
        created_address: matches!(frame.call_type, CallType::Create | CallType::Create2)
            .then_some(frame.to)
            .flatten(),
        author: None,
        reward_type: None,
        refund_address: None,
        balance: None,
    });

    for (idx, child) in frame.calls.iter().enumerate() {
        let child_ordinal = idx.min(u32::MAX as usize) as u32;
        let mut child_path = trace_address.clone();
        child_path.push(child_ordinal);
        push_projection(
            child,
            Some(frame_index),
            depth.saturating_add(1),
            child_path,
            child_ordinal,
            frames,
            traces,
        );
    }
}

fn trace_type(call_type: CallType) -> &'static str {
    match call_type {
        CallType::Create | CallType::Create2 => "create",
        CallType::SelfDestruct => "suicide",
        CallType::Call
        | CallType::StaticCall
        | CallType::DelegateCall
        | CallType::CallCode
        | CallType::TopLevel => "call",
    }
}

fn call_type(call_type: CallType) -> Option<&'static str> {
    match call_type {
        CallType::Call | CallType::TopLevel => Some("call"),
        CallType::StaticCall => Some("staticcall"),
        CallType::DelegateCall => Some("delegatecall"),
        CallType::CallCode => Some("callcode"),
        CallType::Create => Some("create"),
        CallType::Create2 => Some("create2"),
        CallType::SelfDestruct => None,
    }
}
