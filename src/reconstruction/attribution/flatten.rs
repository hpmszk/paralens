use crate::reconstruction::trace_rpc::{project_call_tree, NormalizedCallFrame};

use super::types::ExecutionFrame;

pub fn flatten_call_tree(root: &NormalizedCallFrame) -> Vec<ExecutionFrame> {
    project_call_tree(root).0
}
