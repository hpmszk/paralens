use crate::reconstruction::attribution::CallType;
use crate::reconstruction::boundary::RawTrace;
use crate::reconstruction::trace_rpc::NormalizedCallFrame;

#[must_use]
pub fn synthesize_raw_traces(root: &NormalizedCallFrame) -> Vec<RawTrace> {
    let mut traces = Vec::new();
    push_trace(root, Vec::new(), &mut traces);
    traces
}

fn push_trace(frame: &NormalizedCallFrame, trace_address: Vec<u32>, out: &mut Vec<RawTrace>) {
    out.push(RawTrace {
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
        let mut child_path = trace_address.clone();
        child_path.push(idx.min(u32::MAX as usize) as u32);
        push_trace(child, child_path, out);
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
