//! Execution-ordered movement reconstruction.
//!
//! ## Ordering guarantees
//!
//! Every `Movement` receives an `execution_index` matching EVM execution order
//! to the maximum precision available from `eth_trace` + receipt data (no vmTrace).
//!
//! ### Log movements
//! Sorted by global `log_index` — EVM receipt order, authoritative.
//!
//! ### Trace-sourced ETH movements
//! ETH is credited to the callee at **frame entry**, before any callee code runs.
//! Correct sort position = just before the first log anywhere inside that call's
//! execution subtree.
//!
//! ### Sort keys (explicit total order — no `2m−1` on unsigned line)
//!
//! Events are ordered by `(anchor_log_index, phase, tie_break)`:
//!
//! | Kind | anchor | phase | tie_break |
//! |------|--------|-------|-----------|
//! | Top-level tx value | — | (prepended; always `execution_index` 0) | — |
//! | Trace: first subtree log at `m` | `m` | `0` | `trace_raw_index` |
//! | Log | `log_index` | `1` | `0` |
//! | Trace: no subtree logs; after left siblings through `M` | `M` | `2` | `trace_raw_index` |
//!
//! At the same `anchor`, phase order is `0 < 1 < 2`, so trace-at-entry always sorts
//! before the log at `m` (including **`m == 0`**, which the old `2m−1` encoding could not represent).
//!
//! **Caller-contract logs:** When a value trace is `from=C, to=…` but a related ERC-20 log has
//! `log.address=C` (unwrap / burn on `C`), host assignment may not attach that log to the trace
//! row (callee ≠ `C`). We still take `min(log_index | log.address == trace.from)` as a lower bound
//! so the native leg sorts before those logs.
//!
//! ## Log host assignment (structural)
//!
//! Logs are merged with the **trace preorder tree** by simulating call stack push/pop:
//! enter the next trace row whenever it is a direct child of the current top, and pop when
//! `next_unentered_index` has moved past a frame’s `subtree_last` index (that subtree’s
//! rows are fully scheduled). Between receipt-ordered logs this replays value-less call
//! activity so the stack reaches the frame that actually emits the next log.
//!
//! This avoids **depth bias** (deepest callee match) which collapses same-token calls on
//! different branches onto one host and breaks subtree windows.
//!
//! ## Known hard limits (require vmTrace to fix)
//! - Delegatecall / proxy: `log.address` is the implementation; host assignment misses
//!   the proxy frame. Affected logs become unanchored; they still sort correctly by
//!   `log_index`, but `call_depth` metadata will read `0`.
//! - Reentrancy: DFS order diverges from real execution order for reentrant frames.

use alloy_primitives::{Address, U256};

use crate::engine::boundary::{RawLog, RawTrace, RawTransaction};
use crate::engine::hash::{self, MOVEMENT_ID_ABSENT};

use super::reconstruction::{
    encode_asset_wire, AssetId, Movement, MovementOrigin, MovementSource,
    ERC1155_TRANSFER_SINGLE_TOPIC0, ERC20_TOPIC0, TX_STATUS_SUCCESS,
};

// ── debug ─────────────────────────────────────────────────────────────────────

fn dump_execution_streams_enabled() -> bool {
    std::env::var("PARALENS_DUMP_EXECUTION_TIMELINE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(true)
}

fn dump_execution_streams(raw: &RawTransaction, movements: &[Movement]) {
    eprintln!("TRACE EVENT STREAM:");
    if raw.value > U256::ZERO {
        if let Some(to) = raw.to {
            if !raw.from.is_zero() && !to.is_zero() {
                eprintln!("  (tx top-level) native from={:#x} to={:#x}", raw.from, to);
            }
        }
    }
    for (i, trace) in raw.traces.iter().enumerate() {
        if try_trace_movement(trace, i).is_some() {
            eprintln!(
                "  traces[{i}] depth={} from={:#x} to={:?}",
                trace.trace_address.len(),
                trace.from,
                trace.to.or(trace.created_address),
            );
        }
    }
    eprintln!("LOG EVENT STREAM (global receipt order):");
    let mut lines: Vec<(u32, String)> = Vec::new();
    let (sub_min, sub_max, log_hosts) = subtree_bounds_and_log_hosts(&raw.logs, &raw.traces);
    for (log, rh) in raw.logs.iter().zip(log_hosts.iter()) {
        if let Some(pm) = try_log_movement(log, &raw.traces, *rh) {
            let li = pm.log_index.unwrap_or(0);
            lines.push((li, format!("  log_index={li} host={rh:?} depth={}", pm.call_depth)));
        }
    }
    lines.sort_by_key(|(k, _)| *k);
    for (_, line) in lines { eprintln!("{line}"); }
    eprintln!("MERGED EVENT STREAM:");
    for m in movements {
        let src = match m.movement_source { MovementSource::Trace => "Trace", MovementSource::Log => "Log" };
        eprintln!(
            "  ex={} src={src} exec_caller={:#x} depth={} origin={:?} log_index={:?} trace_idx={:?} amount={:?} asset={:?}",
            m.execution_index,
            m.execution_caller,
            m.host_trace_depth,
            m.origin,
            m.log_index,
            m.trace_raw_index,
            m.amount,
            m.asset
        );
    }
}

// ── types ─────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct PendingMovement {
    from: Address,
    to: Address,
    asset: AssetId,
    amount: U256,
    call_depth: u16,
    origin: MovementOrigin,
    log_index: Option<u32>,
    trace_raw_index: Option<u32>,
    trace_path_for_id: Vec<u32>,
    host_trace_index: Option<usize>,
}

fn trace_path_wire(path: &[u32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(path.len() * 4);
    for n in path { v.extend_from_slice(&n.to_be_bytes()); }
    v
}

// ── trace tree helpers (preorder / `trace_address` sorted) ────────────────────

fn trace_callee(t: &RawTrace) -> Option<Address> {
    t.to.or(t.created_address).filter(|a| !a.is_zero())
}

/// Last trace array index belonging to the subtree rooted at `i` (inclusive).
fn subtree_last(traces: &[RawTrace], i: usize) -> usize {
    let n = traces.len();
    if i >= n {
        return i;
    }
    let pa = traces[i].trace_address.as_slice();
    let mut j = i + 1;
    while j < n {
        let ja = traces[j].trace_address.as_slice();
        if ja.len() > pa.len() && ja.get(..pa.len()) == Some(pa) {
            j += 1;
        } else {
            break;
        }
    }
    j - 1
}

fn is_direct_child(traces: &[RawTrace], parent: usize, child: usize) -> bool {
    if parent >= traces.len() || child >= traces.len() || child <= parent {
        return false;
    }
    let pa = traces[parent].trace_address.as_slice();
    let ca = traces[child].trace_address.as_slice();
    ca.len() == pa.len() + 1 && ca.get(..pa.len()) == Some(pa)
}

/// One host trace index per log (same order as `raw_logs`), from call-stack simulation.
fn assign_log_hosts_by_trace_stack(raw_logs: &[RawLog], traces: &[RawTrace]) -> Vec<Option<usize>> {
    let mut hosts = vec![None; raw_logs.len()];
    if traces.is_empty() || raw_logs.is_empty() {
        return hosts;
    }

    let mut order: Vec<usize> = (0..raw_logs.len()).collect();
    order.sort_by_key(|&i| raw_logs[i].log_index);

    let mut stack: Vec<usize> = Vec::new();
    let mut next_open = 0usize;

    for idx in order {
        let log = &raw_logs[idx];

        loop {
            let mut progressed = false;
            while let Some(&top) = stack.last() {
                if next_open > subtree_last(traces, top) {
                    stack.pop();
                    progressed = true;
                } else {
                    break;
                }
            }
            if next_open < traces.len() {
                let parent_ok = stack.is_empty()
                    || is_direct_child(traces, *stack.last().unwrap(), next_open);
                if parent_ok {
                    stack.push(next_open);
                    next_open += 1;
                    progressed = true;
                } else if stack.last().is_some() {
                    stack.pop();
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }

        loop {
            let Some(&top) = stack.last() else { break };
            if trace_callee(&traces[top]) != Some(log.address) {
                break;
            }
            if next_open < traces.len()
                && is_direct_child(traces, top, next_open)
                && trace_callee(&traces[next_open]) == Some(log.address)
            {
                stack.push(next_open);
                next_open += 1;
            } else {
                break;
            }
        }

        let host = stack
            .last()
            .copied()
            .filter(|&t| trace_callee(&traces[t]) == Some(log.address));
        hosts[idx] = host;
    }

    hosts
}

// ── subtree log bounds ────────────────────────────────────────────────────────

/// Computes per-trace `(subtree_min_log, subtree_max_log)` where "subtree" means
/// the trace itself plus all descendants (those whose `trace_address` starts with
/// this trace's `trace_address`).
///
/// `hosts[k]` = host trace index for `raw_logs[k]`, pre-computed.
fn compute_subtree_bounds(
    raw_logs: &[RawLog],
    hosts: &[Option<usize>],
    traces: &[RawTrace],
) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let n = traces.len();
    let mut sub_min: Vec<Option<u32>> = vec![None; n];
    let mut sub_max: Vec<Option<u32>> = vec![None; n];

    for (log, &host_opt) in raw_logs.iter().zip(hosts.iter()) {
        let Some(hi) = host_opt else { continue };
        if hi >= n { continue; }
        let li = log.log_index;

        // Update the host trace itself
        sub_min[hi] = Some(sub_min[hi].map_or(li, |m| m.min(li)));
        sub_max[hi] = Some(sub_max[hi].map_or(li, |m| m.max(li)));

        // Propagate upward to all ancestors.
        // An ancestor j satisfies: hi's trace_address starts with j's trace_address
        // (and is strictly longer, ruling out self).
        let hi_addr = traces[hi].trace_address.as_slice();
        for j in 0..hi {
            let j_addr = traces[j].trace_address.as_slice();
            if hi_addr.len() > j_addr.len() && hi_addr.starts_with(j_addr) {
                sub_min[j] = Some(sub_min[j].map_or(li, |m| m.min(li)));
                sub_max[j] = Some(sub_max[j].map_or(li, |m| m.max(li)));
            }
        }
    }
    (sub_min, sub_max)
}

// ── trace / log sort keys ─────────────────────────────────────────────────────

/// Phase at a given `anchor` log index. Ordering: `TRACE_BEFORE < LOG < TRACE_AFTER_SIBLING`.
const PHASE_TRACE_BEFORE_SUBTREE_LOG: u8 = 0;
const PHASE_LOG: u8 = 1;
const PHASE_TRACE_AFTER_LEFT_SUBTREE: u8 = 2;

type SortTriple = (u32, u8, u32);

/// `(subtree_min_log, subtree_max_log)` per trace and structural host index per log row.
fn subtree_bounds_and_log_hosts(
    raw_logs: &[RawLog],
    traces: &[RawTrace],
) -> (Vec<Option<u32>>, Vec<Option<u32>>, Vec<Option<usize>>) {
    let hosts = assign_log_hosts_by_trace_stack(raw_logs, traces);
    let (sub_min, sub_max) = compute_subtree_bounds(raw_logs, &hosts, traces);
    (sub_min, sub_max, hosts)
}

/// Logs emitted by `traces[i].from` (e.g. WETH `Withdrawal`: native trace is `from=WETH,to=user` but the
/// burn `Transfer` has `log.address=WETH` and may not host to that trace row). Still causally after frame entry.
fn min_log_index_for_contract(traces: &[RawTrace], raw_logs: &[RawLog], i: usize) -> Option<u32> {
    let from_c = traces.get(i)?.from;
    if from_c.is_zero() {
        return None;
    }
    raw_logs
        .iter()
        .filter(|l| l.address == from_c)
        .map(|l| l.log_index)
        .min()
}

/// Sort triple for trace `i`'s value-bearing frame: before first subtree log, or after left siblings.
fn trace_sort_triple(
    i: usize,
    traces: &[RawTrace],
    raw_logs: &[RawLog],
    sub_min: &[Option<u32>],
    sub_max: &[Option<u32>],
    global_max_log: Option<u32>,
) -> SortTriple {
    let tie = i as u32;
    let hosted_min = sub_min[i];
    let contract_log_min = min_log_index_for_contract(traces, raw_logs, i);
    let first_in_frame = match (hosted_min, contract_log_min) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    if let Some(m) = first_in_frame {
        return (m, PHASE_TRACE_BEFORE_SUBTREE_LOG, tie);
    }
    let i_addr = traces[i].trace_address.as_slice();
    let mut left_sib_max: Option<u32> = None;
    for j in 0..i {
        let j_addr = traces[j].trace_address.as_slice();
        let j_is_ancestor = i_addr.len() > j_addr.len() && i_addr.starts_with(j_addr);
        if !j_is_ancestor {
            if let Some(m) = sub_max[j] {
                left_sib_max = Some(left_sib_max.map_or(m, |cur| cur.max(m)));
            }
        }
    }
    if let Some(m) = left_sib_max {
        (m, PHASE_TRACE_AFTER_LEFT_SUBTREE, tie)
    } else if let Some(gmax) = global_max_log {
        (gmax, PHASE_TRACE_AFTER_LEFT_SUBTREE, tie)
    } else {
        (0, PHASE_TRACE_BEFORE_SUBTREE_LOG, tie)
    }
}

// ── movement constructors ─────────────────────────────────────────────────────

fn try_trace_movement(trace: &RawTrace, raw_index: usize) -> Option<PendingMovement> {
    if trace.trace_type.as_deref() == Some("reward") {
        if trace.error.is_some() { return None; }
        let author = trace.author.filter(|a| !a.is_zero())?;
        let amt = if trace.value > U256::ZERO {
            trace.value
        } else if let Some(b) = trace.balance.filter(|b| *b > U256::ZERO) {
            b
        } else {
            return None;
        };
        let from = if trace.from.is_zero() { Address::ZERO } else { trace.from };
        let depth = trace.trace_address.len().min(u16::MAX as usize) as u16;
        return Some(PendingMovement {
            from, to: author,
            asset: AssetId::NativeEth, amount: amt,
            call_depth: depth, origin: MovementOrigin::BlockReward,
            log_index: None, trace_raw_index: Some(raw_index as u32),
            trace_path_for_id: trace.trace_address.clone(),
            host_trace_index: Some(raw_index),
        });
    }

    let is_root_create = trace.trace_address.is_empty()
        && trace.trace_type.as_deref() == Some("create");
    if trace.trace_address.is_empty() && !is_root_create { return None; }
    if trace.value == U256::ZERO || trace.error.is_some() { return None; }
    if matches!(trace.call_type.as_deref(), Some("delegatecall") | Some("staticcall")) {
        return None;
    }
    let ok = trace.trace_type.as_deref()
        .map_or(true, |t| matches!(t, "call" | "selfdestruct" | "suicide" | "create"));
    if !ok { return None; }
    let to = trace.to.or(trace.created_address).filter(|a| !a.is_zero())?;
    if trace.from.is_zero() && trace.trace_type.as_deref() != Some("create") { return None; }
    let depth = trace.trace_address.len().min(u16::MAX as usize) as u16;
    Some(PendingMovement {
        from: trace.from, to,
        asset: AssetId::NativeEth, amount: trace.value,
        call_depth: depth, origin: MovementOrigin::TraceCall,
        log_index: None, trace_raw_index: Some(raw_index as u32),
        trace_path_for_id: trace.trace_address.clone(),
        host_trace_index: Some(raw_index),
    })
}

fn try_log_movement(
    log: &RawLog,
    traces: &[RawTrace],
    refined_host: Option<usize>,
) -> Option<PendingMovement> {
    if log.topics.len() < 3 { return None; }
    let call_depth = refined_host
        .and_then(|i| traces.get(i))
        .map(|t| t.trace_address.len().min(u16::MAX as usize) as u16)
        .unwrap_or(0);

    if log.topics[0] == ERC1155_TRANSFER_SINGLE_TOPIC0
        && log.topics.len() >= 4 && log.data.len() >= 64
    {
        let from = Address::from_slice(&log.topics[2][12..32]);
        let to   = Address::from_slice(&log.topics[3][12..32]);
        let token_id = U256::from_be_slice(&log.data[0..32]);
        let amount   = U256::from_be_slice(&log.data[32..64]);
        if amount == U256::ZERO { return None; }
        return Some(PendingMovement {
            from, to, asset: AssetId::Erc1155(log.address, token_id), amount,
            call_depth, origin: MovementOrigin::Erc1155TransferLog,
            log_index: Some(log.log_index), trace_raw_index: None,
            trace_path_for_id: Vec::new(),
            host_trace_index: refined_host,
        });
    }

    if log.topics[0] != ERC20_TOPIC0 { return None; }
    let from = Address::from_slice(&log.topics[1][12..32]);
    let to   = Address::from_slice(&log.topics[2][12..32]);
    if from.is_zero() && to.is_zero() { return None; }

    if log.topics.len() >= 4 {
        let token_id = U256::from_be_slice(&log.topics[3]);
        return Some(PendingMovement {
            from, to, asset: AssetId::Nft(log.address, token_id),
            amount: U256::from(1u8), call_depth,
            origin: MovementOrigin::Erc721TransferLog,
            log_index: Some(log.log_index), trace_raw_index: None,
            trace_path_for_id: Vec::new(),
            host_trace_index: refined_host,
        });
    }

    let amount = if log.data.len() >= 32 {
        U256::from_be_slice(&log.data[0..32])
    } else { U256::ZERO };
    if amount == U256::ZERO { return None; }

    Some(PendingMovement {
        from, to, asset: AssetId::Erc20(log.address), amount,
        call_depth, origin: MovementOrigin::Erc20TransferLog,
        log_index: Some(log.log_index), trace_raw_index: None,
        trace_path_for_id: Vec::new(),
        host_trace_index: refined_host,
    })
}

// ── public entry point ────────────────────────────────────────────────────────

pub fn rebuild_movements(raw: &RawTransaction, require_success: bool) -> Vec<Movement> {
    if require_success && raw.status != TX_STATUS_SUCCESS {
        return Vec::new();
    }
    let tx_hash_bytes: [u8; 32] = raw.hash.0;
    let traces = &raw.traces;

    let (sub_min, sub_max, log_hosts) = subtree_bounds_and_log_hosts(&raw.logs, traces);
    let global_max_log = raw.logs.iter().map(|l| l.log_index).max();

    let mut tx_value: Option<PendingMovement> = None;
    if raw.value > U256::ZERO {
        if let Some(to) = raw.to {
            if !raw.from.is_zero() && !to.is_zero() {
                tx_value = Some(PendingMovement {
                    from: raw.from,
                    to,
                    asset: AssetId::NativeEth,
                    amount: raw.value,
                    call_depth: 0,
                    origin: MovementOrigin::TxValue,
                    log_index: None,
                    trace_raw_index: None,
                    trace_path_for_id: Vec::new(),
                    host_trace_index: None,
                });
            }
        }
    }

    let mut pending: Vec<(SortTriple, PendingMovement)> = Vec::new();

    for (log, refined_host) in raw.logs.iter().zip(log_hosts.iter()) {
        if let Some(pm) = try_log_movement(log, traces, *refined_host) {
            let li = pm.log_index.unwrap_or(0);
            let key = (li, PHASE_LOG, 0);
            pending.push((key, pm));
        }
    }

    for (i, trace) in traces.iter().enumerate() {
        if let Some(pm) = try_trace_movement(trace, i) {
            let key = trace_sort_triple(i, traces, &raw.logs, &sub_min, &sub_max, global_max_log);
            pending.push((key, pm));
        }
    }

    pending.sort_by(|(a, _), (b, _)| a.cmp(b));

    fn finish_movement(
        tx_hash_bytes: &[u8; 32],
        execution_index: u32,
        pm: PendingMovement,
        traces: &[RawTrace],
    ) -> Movement {
        let wire = encode_asset_wire(&pm.asset);
        let log_ix = pm.log_index.unwrap_or(MOVEMENT_ID_ABSENT);
        let path_wire = trace_path_wire(&pm.trace_path_for_id);
        let movement_id = hash::movement_id(
            tx_hash_bytes,
            pm.origin.to_u8(),
            log_ix,
            &path_wire,
            pm.from,
            pm.to,
            &wire,
            pm.amount,
        );
        let execution_caller = match pm.host_trace_index {
            Some(i) => traces
                .get(i)
                .map(|t| t.from)
                .unwrap_or(Address::ZERO),
            None => match pm.origin {
                MovementOrigin::TxValue => pm.from,
                MovementOrigin::Erc20TransferLog
                | MovementOrigin::Erc721TransferLog
                | MovementOrigin::Erc1155TransferLog => Address::ZERO,
                MovementOrigin::TraceCall | MovementOrigin::BlockReward => pm.from,
            },
        };
        Movement {
            movement_id,
            from: pm.from,
            to: pm.to,
            asset: pm.asset,
            amount: pm.amount,
            execution_index,
            execution_caller,
            call_depth: pm.call_depth,
            origin: pm.origin,
            log_index: pm.log_index,
            trace_raw_index: pm.trace_raw_index,
            movement_source: MovementSource::from(pm.origin),
            host_trace_depth: pm.call_depth as u32,
        }
    }

    let cap = tx_value.is_some() as usize + pending.len();
    let mut movements: Vec<Movement> = Vec::with_capacity(cap);
    let mut next_ex: u32 = 0;
    if let Some(pm) = tx_value {
        movements.push(finish_movement(&tx_hash_bytes, next_ex, pm, traces));
        next_ex += 1;
    }
    for (_, pm) in pending {
        movements.push(finish_movement(&tx_hash_bytes, next_ex, pm, traces));
        next_ex += 1;
    }

    if dump_execution_streams_enabled() {
        dump_execution_streams(raw, &movements);
    }
    movements
}

#[cfg(test)]
mod timeline_sort_tests {
    use super::*;

    fn addr_tail(b: u8) -> Address {
        let mut raw = [0u8; 20];
        raw[19] = b;
        Address::from(raw)
    }

    fn trace_row(from: Address, to: Address, path: Vec<u32>) -> RawTrace {
        RawTrace {
            from,
            to: Some(to),
            value: U256::ZERO,
            trace_address: path,
            error: None,
            trace_type: Some("call".to_string()),
            call_type: Some("call".to_string()),
            created_address: None,
            author: None,
            reward_type: None,
            refund_address: None,
            balance: None,
        }
    }

    fn erc20_transfer_log(token: Address, from: Address, to: Address, amount: u128, log_index: u32) -> RawLog {
        let mut t_from = [0u8; 32];
        let mut t_to = [0u8; 32];
        t_from[12..32].copy_from_slice(from.as_slice());
        t_to[12..32].copy_from_slice(to.as_slice());
        RawLog {
            address: token,
            topics: vec![ERC20_TOPIC0, t_from, t_to],
            data: U256::from(amount).to_be_bytes::<32>().to_vec(),
            log_index,
        }
    }

    /// Same token contract on two DFS branches ([0,0] vs [1,0,0]) must not both bind to the deeper row.
    #[test]
    fn structural_hosts_split_same_callee_branches() {
        let a = addr_tail(1);
        let b = addr_tail(2);
        let c = addr_tail(3);
        let d = addr_tail(4);
        let kiz = addr_tail(0x77);
        let x = addr_tail(10);
        let y = addr_tail(11);
        let z = addr_tail(12);
        let w = addr_tail(13);

        let traces = vec![
            trace_row(a, b, vec![]),
            trace_row(b, kiz, vec![0]),
            trace_row(kiz, x, vec![0, 0]),
            trace_row(a, c, vec![1]),
            trace_row(c, d, vec![1, 0]),
            trace_row(d, kiz, vec![1, 0, 0]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, x, y, 100, 25),
            erc20_transfer_log(kiz, z, w, 200, 28),
        ];
        let hosts = assign_log_hosts_by_trace_stack(&logs, &traces);
        assert_eq!(hosts, vec![Some(2), Some(5)]);
    }

    #[test]
    fn sort_triple_orders_trace_before_log_at_anchor_zero() {
        assert!((0u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32) < (0u32, PHASE_LOG, 0u32));
    }

    #[test]
    fn sort_triple_interleaves_trace_log_at_nonzero_anchor() {
        assert!((1u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32) < (1u32, PHASE_LOG, 0u32));
        assert!((1u32, PHASE_LOG, 0u32) < (2u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 1u32));
    }

    #[test]
    fn trace_after_left_subtree_sorts_after_log_at_same_anchor() {
        assert!((3u32, PHASE_LOG, 0u32) < (3u32, PHASE_TRACE_AFTER_LEFT_SUBTREE, 0u32));
        assert!((3u32, PHASE_TRACE_AFTER_LEFT_SUBTREE, 0u32) < (4u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 1u32));
    }
}