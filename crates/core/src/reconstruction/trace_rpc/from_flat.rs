//! Rebuild a nested [`NormalizedCallFrame`] from a flat, Parity-style trace list.
//!
//! HyperSync (`eth-traces.hypersync.xyz`) serves traces in the flat
//! `trace_transaction` form — one record per call, located in the tree by
//! `trace_address` — plus event logs as a *separate*, unanchored list. Geth's
//! `callTracer + withLog` (what [`super::geth`] consumes) instead gives a nested
//! tree with frame-local logs. This module is the inverse of
//! [`super::synthesize`] (tree → flat): it reassembles the nested tree from the
//! flat records and re-attributes receipt logs to the frame that emitted them,
//! so the rest of L1–L6 is agnostic to which provider produced the trace.
//!
//! Log re-attribution reuses the same heuristic the movement timeline already
//! trusts ([`crate::reconstruction::movements::log_host`]): each receipt log is
//! hosted on the call frame whose callee address emitted it, windowed by
//! execution order. Any log that fails to host (rare: e.g. emitted address with
//! no matching callee) falls back to the root frame so the attributed-log count
//! always equals the receipt-log count, which `reconcile_attributed_logs_to_receipt`
//! requires.

use alloy_primitives::{Address, B256, U256};
use std::collections::HashMap;

use crate::reconstruction::attribution::CallType;
use crate::reconstruction::boundary::{sort_traces_depth_first, RawLog, RawTrace};
use crate::reconstruction::movements::log_host::subtree_bounds_and_log_hosts;
use crate::reconstruction::movements::v4::V4_POOL_MANAGER;
use crate::reconstruction::trace_rpc::normalize::{NormalizedCallFrame, NormalizedCallFrameLog};
use crate::reconstruction::trace_rpc::synthesize::synthesize_raw_traces;

/// One node of a flat Parity-style trace, normalized into engine primitives.
///
/// `to` is the *effective callee*: the called address for `call`, the created
/// contract for `create`, the refund recipient for `suicide`. This matches the
/// semantics [`crate::reconstruction::movements::log_host::trace_callee`] and the
/// attribution layer expect.
#[derive(Debug, Clone)]
pub struct FlatTrace {
    pub trace_address: Vec<u32>,
    pub call_type: CallType,
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub gas: U256,
    pub gas_used: U256,
    pub input: Vec<u8>,
    pub error: Option<String>,
}

/// Reassemble the nested call tree and re-attribute `receipt_logs` to frames.
///
/// Returns an error only when the flat list has no root (`trace_address == []`),
/// which indicates a malformed or empty trace response.
pub fn build_call_tree(
    mut flats: Vec<FlatTrace>,
    receipt_logs: &[RawLog],
) -> Result<NormalizedCallFrame, String> {
    if flats.is_empty() {
        return Err("empty trace list: no root frame".to_string());
    }
    // Depth-first by trace_address so children resolve in canonical order.
    flats.sort_by(|a, b| cmp_trace_addr(&a.trace_address, &b.trace_address));

    // parent path -> child indices (in last-element order via the depth-first sort).
    let mut children_of: HashMap<Vec<u32>, Vec<usize>> = HashMap::new();
    let mut root_idx: Option<usize> = None;
    for (i, f) in flats.iter().enumerate() {
        match f.trace_address.split_last() {
            None => {
                if root_idx.is_some() {
                    return Err("multiple root frames in trace list".to_string());
                }
                root_idx = Some(i);
            }
            Some((_, parent)) => {
                children_of.entry(parent.to_vec()).or_default().push(i);
            }
        }
    }
    let root_idx = root_idx.ok_or_else(|| "no root frame (trace_address == [])".to_string())?;

    let mut root = build_node(root_idx, true, &flats, &children_of);

    // Re-attribute receipt logs to frames using the canonical synthesized traces.
    // RawTrace index == frame depth-first index == NormalizedCallFrame pre-order index.
    let raw_traces = synthesize_raw_traces(&root);
    debug_assert!({
        let mut sorted = raw_traces.clone();
        sort_traces_depth_first(&mut sorted);
        sorted
            .iter()
            .zip(&raw_traces)
            .all(|(a, b)| a.trace_address == b.trace_address)
    });
    // Host on the EVM *execution context* address, not the callee: a LOG emitted
    // inside a delegatecall/callcode carries the caller's address (`from`), since
    // code runs in the caller's context. Geth's `withLog` encodes this directly;
    // here we remap the hosting view's callee to `from` for those frames so the
    // shared windowing heuristic resolves proxy-emitted logs onto the right frame
    // instead of dropping them to the root. Frame *order* is unchanged, so the
    // returned indices still line up with the depth-first frame index.
    let hosting_traces = delegate_aware_hosting_view(&raw_traces);
    let (_, _, hosts) = subtree_bounds_and_log_hosts(receipt_logs, &hosting_traces);

    let mut logs_by_frame: HashMap<usize, Vec<NormalizedCallFrameLog>> = HashMap::new();
    for (log, host) in receipt_logs.iter().zip(hosts.iter()) {
        let frame_index = host.unwrap_or(0); // root fallback keeps counts aligned
        logs_by_frame
            .entry(frame_index)
            .or_default()
            .push(NormalizedCallFrameLog {
                address: log.address,
                topics: log.topics.iter().map(|t| B256::from(*t)).collect(),
                data: log.data.clone(),
                index: log.log_index,
                // Intra-frame position is recomputed (logs are sorted by index and
                // reconciled against the receipt downstream), so u32::MAX — "after
                // all child calls" — is a safe placeholder.
                position: u32::MAX,
            });
    }

    let mut next_frame_index = 0usize;
    attach_logs(&mut root, &mut next_frame_index, &mut logs_by_frame);
    Ok(root)
}

fn build_node(
    idx: usize,
    is_root: bool,
    flats: &[FlatTrace],
    children_of: &HashMap<Vec<u32>, Vec<usize>>,
) -> NormalizedCallFrame {
    let f = &flats[idx];
    let call_type = if is_root {
        CallType::TopLevel
    } else {
        f.call_type
    };
    let sighash =
        (f.input.len() >= 4).then(|| f.input[..4].try_into().expect("slice is exactly 4 bytes"));
    // Mirror `normalize_call_frame`: full input preserved only for protocol
    // decoders that need static calldata fields.
    let input = (f.input.len() >= 4
        && (f.to == Some(V4_POOL_MANAGER)
            || f.to
                .is_some_and(|to| format!("{to:#x}") == crate::morpho::MORPHO_BLUE_ADDRESS)))
    .then(|| f.input.clone());

    let calls = children_of
        .get(&f.trace_address)
        .map(|kids| {
            kids.iter()
                .map(|&c| build_node(c, false, flats, children_of))
                .collect()
        })
        .unwrap_or_default();

    NormalizedCallFrame {
        call_type,
        from: f.from,
        to: f.to,
        value: f.value,
        sighash,
        input,
        gas: f.gas,
        gas_used: f.gas_used,
        error: f.error.clone(),
        revert_reason: None,
        calls,
        logs: Vec::new(),
    }
}

/// Pre-order walk matching [`synthesize::project_call_tree`]; assigns each frame
/// the logs hosted on its depth-first index.
fn attach_logs(
    node: &mut NormalizedCallFrame,
    next_frame_index: &mut usize,
    logs_by_frame: &mut HashMap<usize, Vec<NormalizedCallFrameLog>>,
) {
    let frame_index = *next_frame_index;
    *next_frame_index += 1;
    if let Some(mut logs) = logs_by_frame.remove(&frame_index) {
        logs.sort_by_key(|l| l.index);
        node.logs = logs;
    }
    for child in &mut node.calls {
        attach_logs(child, next_frame_index, logs_by_frame);
    }
}

/// Copy of `traces` whose delegatecall/callcode frames present `from` as their
/// callee, so address-matched log hosting targets the execution-context account
/// (where `LOG` opcodes attribute) rather than the delegated-to code address.
fn delegate_aware_hosting_view(traces: &[RawTrace]) -> Vec<RawTrace> {
    traces
        .iter()
        .map(|t| {
            let mut t = t.clone();
            if matches!(
                t.call_type.as_deref(),
                Some("delegatecall") | Some("callcode")
            ) {
                t.to = Some(t.from);
                t.created_address = None;
            }
            t
        })
        .collect()
}

fn cmp_trace_addr(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let n = a.len().min(b.len());
    for i in 0..n {
        match a[i].cmp(&b[i]) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::address;

    fn flat(path: &[u32], ct: CallType, from: Address, to: Option<Address>) -> FlatTrace {
        FlatTrace {
            trace_address: path.to_vec(),
            call_type: ct,
            from,
            to,
            value: U256::ZERO,
            gas: U256::ZERO,
            gas_used: U256::ZERO,
            input: Vec::new(),
            error: None,
        }
    }

    #[test]
    fn rebuilds_nesting_from_trace_address() {
        let a = address!("0x00000000000000000000000000000000000000a0");
        let b = address!("0x00000000000000000000000000000000000000b0");
        let c = address!("0x00000000000000000000000000000000000000c0");
        let d = address!("0x00000000000000000000000000000000000000d0");
        // root -> [0] (a->b), root -> [1] (a->c -> [1,0] c->d)
        let flats = vec![
            flat(&[1, 0], CallType::Call, c, Some(d)),
            flat(&[], CallType::Call, Address::ZERO, Some(a)),
            flat(&[0], CallType::Call, a, Some(b)),
            flat(&[1], CallType::StaticCall, a, Some(c)),
        ];
        let root = build_call_tree(flats, &[]).expect("build");
        assert_eq!(root.call_type, CallType::TopLevel);
        assert_eq!(root.to, Some(a));
        assert_eq!(root.calls.len(), 2);
        assert_eq!(root.calls[0].to, Some(b));
        assert_eq!(root.calls[1].to, Some(c));
        assert_eq!(root.calls[1].call_type, CallType::StaticCall);
        assert_eq!(root.calls[1].calls.len(), 1);
        assert_eq!(root.calls[1].calls[0].to, Some(d));
    }

    #[test]
    fn round_trips_through_synthesize() {
        let a = address!("0x00000000000000000000000000000000000000a0");
        let b = address!("0x00000000000000000000000000000000000000b0");
        let flats = vec![
            flat(&[], CallType::Call, Address::ZERO, Some(a)),
            flat(&[0], CallType::DelegateCall, a, Some(b)),
        ];
        let root = build_call_tree(flats, &[]).expect("build");
        let traces = synthesize_raw_traces(&root);
        assert_eq!(traces.len(), 2);
        assert_eq!(traces[0].trace_address, Vec::<u32>::new());
        assert_eq!(traces[1].trace_address, vec![0]);
        assert_eq!(traces[1].call_type.as_deref(), Some("delegatecall"));
    }

    #[test]
    fn hosts_log_on_emitting_callee_frame() {
        let a = address!("0x00000000000000000000000000000000000000a0");
        let b = address!("0x00000000000000000000000000000000000000b0");
        let flats = vec![
            flat(&[], CallType::Call, Address::ZERO, Some(a)),
            flat(&[0], CallType::Call, a, Some(b)),
        ];
        // One log emitted by b -> must land on the child frame (index 1), not root.
        let logs = vec![RawLog {
            address: b,
            topics: vec![[0u8; 32]],
            data: vec![1, 2, 3],
            log_index: 0,
        }];
        let root = build_call_tree(flats, &logs).expect("build");
        assert!(root.logs.is_empty());
        assert_eq!(root.calls[0].logs.len(), 1);
        assert_eq!(root.calls[0].logs[0].index, 0);
    }

    #[test]
    fn unhostable_log_falls_back_to_root() {
        let a = address!("0x00000000000000000000000000000000000000a0");
        let z = address!("0x00000000000000000000000000000000000000ff");
        let flats = vec![flat(&[], CallType::Call, Address::ZERO, Some(a))];
        let logs = vec![RawLog {
            address: z, // no frame has callee z
            topics: vec![[0u8; 32]],
            data: vec![],
            log_index: 0,
        }];
        let root = build_call_tree(flats, &logs).expect("build");
        // count preserved for reconcile: the lone log lands on root.
        assert_eq!(root.logs.len(), 1);
    }
}
