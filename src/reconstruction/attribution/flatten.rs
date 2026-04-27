use crate::reconstruction::trace_rpc::NormalizedCallFrame;

use super::types::ExecutionFrame;

pub fn flatten_call_tree(root: &NormalizedCallFrame) -> Vec<ExecutionFrame> {
    let mut frames = Vec::new();
    push_frame(root, None, 1, &mut frames);
    frames
}

fn push_frame(
    frame: &NormalizedCallFrame,
    parent_index: Option<usize>,
    depth: u16,
    out: &mut Vec<ExecutionFrame>,
) {
    let frame_index = out.len();
    out.push(ExecutionFrame {
        frame_index,
        parent_index,
        depth,
        call_type: frame.call_type,
        from: frame.from,
        to: frame.to,
        value: frame.value,
        sighash: frame.sighash,
        gas_used: frame.gas_used.to::<u64>(),
        error: frame.error.clone(),
    });
    for child in &frame.calls {
        push_frame(child, Some(frame_index), depth.saturating_add(1), out);
    }
}
