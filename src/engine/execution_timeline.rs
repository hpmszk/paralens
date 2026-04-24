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
//! ## Log host assignment (two-pass structural)
//!
//! **Pass 1 — shallowest callee match.**  Each log is assigned to the shallowest trace
//! whose callee equals `log.address`.  This seeds per-trace `subtree_min/max` windows
//! with a conservative, never-too-deep initial assignment.
//!
//! **Pass 2 — windowed refinement.**  Each log is re-assigned to the *deepest* callee-
//! matching trace whose `[subtree_min, subtree_max]` window (built from pass-1 data)
//! contains `log.log_index`.  A deeper match inside a valid window is more specific.
//!
//! When two calls to the same contract emit logs with no intermediate distinguishing logs
//! between them, the passes cannot separate them — both remain on the shallowest frame.
//! This is an inherent limitation of `eth_trace`-only data; vmTrace is required to resolve it.
//!
//! This approach eliminates **depth bias** (deepest-first collapse) which merges same-token
//! calls on different branches into one host and breaks subtree windows.
//!
//! ## Known hard limits (require vmTrace to fix)
//! - Delegatecall / proxy: `log.address` is the implementation; host assignment misses
//!   the proxy frame. Affected logs become unanchored; they still sort correctly by
//!   `log_index`, but `call_depth` metadata will read `0`.
//! - Reentrancy: DFS order diverges from real execution order for reentrant frames.
//! - Same-contract multi-call with no intermediate logs: both logs map to the shallowest
//!   matching frame; their relative assignment is indeterminate.

use alloy_primitives::{Address, U256};

use ahash::AHashMap;

use crate::engine::boundary::{RawLog, RawTrace, RawTransaction};
use crate::engine::hash::{self, MOVEMENT_ID_ABSENT};

use super::reconstruction::{
    encode_asset_wire, AssetId, Movement, MovementOrigin, MovementSource,
    ERC1155_TRANSFER_SINGLE_TOPIC0, ERC20_TOPIC0, TX_STATUS_SUCCESS,
};

// ── debug ─────────────────────────────────────────────────────────────────────

fn dump_execution_streams_enabled() -> bool {
    false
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
    let (_sub_min, _sub_max, log_hosts) = subtree_bounds_and_log_hosts(&raw.logs, &raw.traces);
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

// ── trace tree helpers ────────────────────────────────────────────────────────

fn trace_callee(t: &RawTrace) -> Option<Address> {
    t.to.or(t.created_address).filter(|a| !a.is_zero())
}

// ── log host assignment (two-pass) ────────────────────────────────────────────

/// Pass 1: assign each log to the **shallowest** trace whose callee equals `log.address`.
///
/// "Shallowest" means the smallest `trace_address.len()`.  Among ties at the same depth,
/// the later (higher-index) trace is preferred as a conservative tie-breaker.
///
/// This seeds `subtree_min/max` windows without the depth-bias that deepest-first
/// assignment produces (where both logs from two separate same-token calls collapse
/// onto the deepest callee, making the windows useless for refinement).
/// Simply := Give the outermost call to this contract, if there are multiple give me the last one executed.
/// i=2  → [1]        (depth 1)
/// i=5  → [0,1]      (depth 2)
/// i=7  → [1]        (depth 1)
/// i=7 wins = result = index 7
fn host_raw_trace_index_shallowest(log: &RawLog, traces: &[RawTrace]) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None; // (trace_index, depth)
    for (i, t) in traces.iter().enumerate() {
        if trace_callee(t) != Some(log.address) {
            continue;
        }
        // dbg!(&t.trace_address,log.address);
        let depth = t.trace_address.len();
        let better = match best {
            None => true,
            Some((bi, bd)) => depth < bd || (depth == bd && i > bi),
        };
        if better {
            best = Some((i, depth));
        }
    }
    best.map(|(i, _)| i)
}

/// Pass 2: refine host assignment using the subtree windows produced from pass-1 data.
///
/// Among all callee-matching traces whose `[sub_min, sub_max]` window contains
/// `log.log_index`, the **deepest** one wins — a deeper window-qualified match is
/// more specific than a shallower one on a different branch.
///
/// Traces with no window (i.e. no logs were assigned to them in pass 1) are skipped;
/// they have no evidence of containing this log.
fn host_raw_trace_index_windowed(
    log: &RawLog,
    traces: &[RawTrace],
    sub_min: &[Option<u32>],
    sub_max: &[Option<u32>],
) -> Option<usize> {
    let li = log.log_index;
    let mut best: Option<(usize, usize)> = None; // (trace_index, depth)
    for (i, t) in traces.iter().enumerate() {
        if trace_callee(t) != Some(log.address) {
            continue;
        }
        let mn = sub_min.get(i).copied().flatten();
        let mx = sub_max.get(i).copied().flatten();
        let in_window = match (mn, mx) {
            (Some(mn), Some(mx)) => li >= mn && li <= mx,
            _ => false,
        };
        if !in_window {
            continue;
        }
        let depth = t.trace_address.len();
        // Prefer deeper match (more specific branch); tie-break by later index.
        let better = match best {
            None => true,
            Some((bi, bd)) => depth > bd || (depth == bd && i > bi),
        };
        if better {
            best = Some((i, depth));
        }
    }
    best.map(|(i, _)| i)
}

// ── subtree log bounds ────────────────────────────────────────────────────────

/// Computes per-trace `(subtree_min_log, subtree_max_log)` where "subtree" means
/// the trace itself plus all descendants (those whose `trace_address` starts with
/// this trace's `trace_address`).
///
/// `hosts[k]` = host trace index for `raw_logs[k]` from pass-1 (shallowest callee match).
///
/// **Why this is not a single pass:** if two ERC-20 logs share `log.address` (same token
/// contract) but come from two different call branches, seeding both onto the shallowest
/// callee frame merges their log indices into one window (e.g. `[25, 28]` on the first
/// branch’s `kiz` frame). Pass-2 refinement then cannot prefer a deeper same-callee frame
/// on another branch. We instead:
/// 1. Seed **unique-callee** logs first (e.g. a router only this branch calls) and
///    propagate **up** the trace tree.
/// 2. Propagate **down** so a child frame inherits its parent’s log-index envelope (so a
///    discriminator log in the parent subtree constrains descendants before we place
///    duplicate-callee logs).
/// 3. Place **duplicate-callee** logs in `log_index` order: each log attaches to the
///    shallowest matching frame whose current window already contains `log_index`, or is
///    still unconstrained *and* is the shallowest duplicate candidate; otherwise we expand
///    either the **deepest** frame that already has window evidence (discriminator path) or
///    the **shallowest** candidate (ambiguous / indistinguishable branches).
fn compute_subtree_bounds(
    raw_logs: &[RawLog],
    hosts_p1: &[Option<usize>],
    traces: &[RawTrace],
) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let n = traces.len();
    let mut sub_min: Vec<Option<u32>> = vec![None; n];
    let mut sub_max: Vec<Option<u32>> = vec![None; n];

    // how many traces calls the same contract address
    // trace.to -> count
    let mut callee_dup_count: AHashMap<Address, usize> = AHashMap::new();
    for t in traces {
        if let Some(c) = trace_callee(t) {
            *callee_dup_count.entry(c).or_insert(0) += 1;
        }
    }

    fn propagate_up(li: u32, hi: usize, traces: &[RawTrace], sub_min: &mut [Option<u32>], sub_max: &mut [Option<u32>]) {
        sub_min[hi] = Some(sub_min[hi].map_or(li, |m| m.min(li)));
        sub_max[hi] = Some(sub_max[hi].map_or(li, |m| m.max(li)));
        let hi_addr = traces[hi].trace_address.as_slice();
        for j in 0..hi {
            let j_addr = traces[j].trace_address.as_slice();
            if hi_addr.len() > j_addr.len() && hi_addr.starts_with(j_addr) {
                sub_min[j] = Some(sub_min[j].map_or(li, |m| m.min(li)));
                sub_max[j] = Some(sub_max[j].map_or(li, |m| m.max(li)));
            }
        }
    }

    // Phase A — logs whose emitting contract is the callee of exactly one trace row.
    for (log, &host_opt) in raw_logs.iter().zip(hosts_p1.iter()) {
        let Some(hi) = host_opt else { continue };
        if hi >= n {
            continue;
        }
        if callee_dup_count.get(&log.address).copied() != Some(1) {
            continue;
        }
        propagate_up(log.log_index, hi, traces, &mut sub_min, &mut sub_max);
    }

    // Inherit parent [min,max] into each child (execution nested under parent).
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| traces[i].trace_address.len());
    for &i in &order {
        let ai = traces[i].trace_address.as_slice();
        if ai.is_empty() {
            continue;
        }
        let parent_path = &ai[0..ai.len() - 1];
        let Some(pi) = traces.iter().position(|t| t.trace_address.as_slice() == parent_path) else {
            continue;
        };
        if let (Some(pmn), Some(pmx)) = (sub_min[pi], sub_max[pi]) {
            sub_min[i] = Some(sub_min[i].map_or(pmn, |m| m.min(pmn)));
            sub_max[i] = Some(sub_max[i].map_or(pmx, |m| m.max(pmx)));
        }
    }

    // Phase B — duplicate-callee logs (sorted by global receipt order).
    let mut log_ixs: Vec<usize> = (0..raw_logs.len()).collect();
    log_ixs.sort_by_key(|&i| raw_logs[i].log_index);

    for lix in log_ixs {
        let log = &raw_logs[lix];
        let Some(_h1) = hosts_p1[lix] else { continue };
        if callee_dup_count.get(&log.address).copied() == Some(1) {
            continue;
        }
        let li = log.log_index;

        let mut candidates: Vec<usize> = traces
            .iter()
            .enumerate()
            .filter(|(_, t)| trace_callee(t) == Some(log.address))
            .map(|(i, _)| i)
            .collect();
        if candidates.is_empty() {
            continue;
        }
        candidates.sort_by(|&a, &b| {
            let da = traces[a].trace_address.len();
            let db = traces[b].trace_address.len();
            da.cmp(&db).then_with(|| a.cmp(&b))
        });
        let shallowest = candidates[0];

        let mut placed = false;
        for &hi in &candidates {
            let (mn, mx) = (sub_min[hi], sub_max[hi]);
            let fits = match (mn, mx) {
                (Some(a), Some(b)) => li >= a && li <= b,
                (None, None) => hi == shallowest,
                _ => false,
            };
            if fits {
                propagate_up(li, hi, traces, &mut sub_min, &mut sub_max);
                placed = true;
                break;
            }
        }
        if placed {
            continue;
        }
        // No candidate window contains `li`.
        //
        // Select the candidate whose window most recently *preceded* `li`:
        // i.e. the candidate with the largest `sub_max` strictly less than `li`.
        // In DFS execution order the branch whose last confirmed log-index is
        // closest-but-before `li` is the one most likely still executing at
        // that point.
        //
        // When two candidates share the same max, prefer the *deeper* one —
        // it is more specific (e.g. a deeper kiz frame that inherited the same
        // discriminator window from its parent is a better match than the
        // shallow sibling-branch frame that also inherited it via the root).
        //
        // If no candidate has a preceding window (all windows start after `li`,
        // or all are still unconstrained), fall back to the shallowest candidate
        // — the conservative, never-too-deep assignment.

        let target = candidates
            .iter()
            .copied()
            .filter(|&i| sub_max[i].map_or(false, |mx| mx < li))
            .max_by(|&a, &b| {
                sub_max[a]
                    .unwrap()
                    .cmp(&sub_max[b].unwrap())
                    .then_with(|| {
                        traces[a]
                            .trace_address
                            .len()
                            .cmp(&traces[b].trace_address.len())
                    })
            })
            .unwrap_or(shallowest);
        propagate_up(li, target, traces, &mut sub_min, &mut sub_max);

    }

    (sub_min, sub_max)
}

// ── trace / log sort keys ─────────────────────────────────────────────────────

const PHASE_TRACE_BEFORE_SUBTREE_LOG: u8 = 0;
const PHASE_LOG: u8 = 1;
const PHASE_TRACE_AFTER_LEFT_SUBTREE: u8 = 2;

type SortTriple = (u32, u8, u32);

/// Run both passes and return `(sub_min, sub_max, final_hosts)`.
///
/// `sub_min`/`sub_max` are derived from pass-1 (shallowest) assignments and are
/// used both for the sort-triple computation and as windows for pass-2 refinement.
fn subtree_bounds_and_log_hosts(
    raw_logs: &[RawLog],
    traces: &[RawTrace],
) -> (Vec<Option<u32>>, Vec<Option<u32>>, Vec<Option<usize>>) {
    // Pass 1: shallowest callee match → seed windows.
    let hosts_p1: Vec<Option<usize>> = raw_logs
        .iter()
        .map(|log| host_raw_trace_index_shallowest(log, traces))
        .collect();
    // dbg!(&hosts_p1);
    let (sub_min, sub_max) = compute_subtree_bounds(raw_logs, &hosts_p1, traces);

    // Pass 2: windowed refinement → deeper, more specific assignment within each window.
    let hosts_p2: Vec<Option<usize>> = raw_logs
        .iter()
        .map(|log| host_raw_trace_index_windowed(log, traces, &sub_min, &sub_max))
        .collect();
    //  dbg!(&sub_min, &sub_max, &hosts_p2);
    (sub_min, sub_max, hosts_p2)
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
    dbg!(&raw);
    //what is raw giving ? what is raw.hash giving
    // dbg!(&raw.hash,&raw.hash.0);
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
        let (origin_trace, origin_uncertain) = match pm.host_trace_index {
            Some(i) => traces
                .get(i)
                .map(|t| {
                    let is_delegatecall =
                        matches!(t.call_type.as_deref(), Some("delegatecall"));
                    let log_sourced = matches!(
                        pm.origin,
                        MovementOrigin::Erc20TransferLog
                            | MovementOrigin::Erc721TransferLog
                            | MovementOrigin::Erc1155TransferLog
                    );
                    // Delegatecall frames have mismatched log.address vs callee —
                    // the assignment is structurally incorrect.
                    let uncertain = is_delegatecall || log_sourced;
                    (t.trace_address.clone(), uncertain)
                })
                .unwrap_or_else(|| {
                    let uncertain = matches!(
                        pm.origin,
                        MovementOrigin::Erc20TransferLog
                            | MovementOrigin::Erc721TransferLog
                            | MovementOrigin::Erc1155TransferLog
                    );
                    (Vec::new(), uncertain)
                }),
            None => {
                let uncertain = matches!(
                    pm.origin,
                    MovementOrigin::Erc20TransferLog
                        | MovementOrigin::Erc721TransferLog
                        | MovementOrigin::Erc1155TransferLog
                );
                (Vec::new(), uncertain)
            }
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
            origin_trace,
            origin_uncertain,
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

    /// Execution-ordered movement reconstruction.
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

    fn erc20_transfer_log(
        token: Address,
        from: Address,
        to: Address,
        amount: u128,
        log_index: u32,
    ) -> RawLog {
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

    // -------------------------------------------------------------------------
    // Original tests – fixed
    // -------------------------------------------------------------------------

    /// Two calls to the same token (kiz) on separate DFS branches must not both collapse
    /// onto the deeper trace row.
    ///
    /// Without intermediate distinguishing logs between log_index 25 and 28, the two-pass
    /// algorithm cannot tell which kiz call produced which log. Both resolve to the
    /// *shallowest* callee‑kiz frame (traces[1], depth 1) – the conservative‑correct answer.
    ///
    /// Trace tree:
    ///   traces[0]: a→b              []
    ///     traces[1]: b→kiz          [0]           ← first branch kiz (depth 1)
    ///       traces[2]: kiz→x       [0,0]
    ///     traces[3]: a→c          [1]            ← second branch outer frame
    ///       traces[4]: c→d        [1,0]
    ///         traces[5]: d→kiz    [1,0,0]        ← second branch kiz (deeper)
    ///
    /// log 25: kiz (ambiguous vs deeper kiz — no discriminator between logs)
    /// log 28: kiz (same; both map to shallowest kiz `traces[1]`)
    #[test]
    fn structural_hosts_no_depth_bias_without_intermediate_logs() {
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

        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);

        // FIXED: both logs go to shallowest kiz (index 1), not to the deeper branch
        assert_eq!(
            hosts[0], Some(1),
            "log[0] must map to shallowest kiz callee (traces[1])"
        );
        assert_eq!(
            hosts[1], Some(1),
            "log[1] must also map to shallowest kiz callee (traces[1])"
        );
        assert_ne!(
            hosts[0], Some(5),
            "must not depth-bias log[0] to the deeper branch"
        );
        assert_ne!(
            hosts[1], Some(5),
            "must not depth-bias log[1] to the deeper branch"
        );
    }

    /// When an intermediate log from a contract exclusive to the second branch exists
    /// between the two kiz logs, the windowed pass can correctly split them.
    ///
    /// Trace tree:
    ///   traces[0]: a→b              []
    ///     traces[1]: b→kiz          [0]           ← kiz call from b (depth 1)
    ///       traces[2]: kiz→x       [0,0]
    ///     traces[3]: a→c          [1]            ← branch 2 outer frame
    ///       traces[4]: c→d        [1,0]
    ///         traces[5]: d→router [1,0,0]        ← exclusive discriminator (depth 3)
    ///         traces[6]: d→kiz    [1,0,0,0]      ← second-branch kiz (depth 4)
    ///
    /// log 25: kiz (b branch — before router discriminator)
    /// log 27: router (branch-2 exclusive discriminator)
    /// log 28: kiz (d branch — after discriminator)
    #[test]
    fn structural_hosts_split_with_intermediate_discriminator() {
        let a = addr_tail(1);
        let b = addr_tail(2);
        let c = addr_tail(3);
        let d = addr_tail(4);
        let kiz = addr_tail(0x77);
        let router = addr_tail(0xAA);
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
            trace_row(d, router, vec![1, 0, 0]),
            trace_row(d, kiz, vec![1, 0, 0, 0]),
        ];

        let logs = vec![
            erc20_transfer_log(kiz, x, y, 100, 25),
            erc20_transfer_log(router, z, w, 50, 27),
            erc20_transfer_log(kiz, z, w, 200, 28),
        ];

        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);

        assert_eq!(hosts[0], Some(1), "first kiz log → shallowest kiz (traces[1])");
        assert_eq!(hosts[1], Some(5), "router log → traces[5]");
        assert_eq!(hosts[2], Some(6), "second kiz log → second‑branch kiz (traces[6])");
    }

    // -------------------------------------------------------------------------
    // NEW TESTS – edge cases inside a single transaction
    // -------------------------------------------------------------------------

    // ----- Basic & corner cases ---------------------------------------------

    /// Trace tree:
    ///   traces[0]: root→token      [0]           ← sole callee = log host
    ///
    /// log  5: token (transfer)
    #[test]
    fn unique_callee_single_log_direct_assignment() {
        let root = addr_tail(1);
        let token = addr_tail(0xAA);
        let (a, b) = (addr_tail(10), addr_tail(11));
        let traces = vec![trace_row(root, token, vec![0])];
        let logs = vec![erc20_transfer_log(token, a, b, 100, 5)];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts[0], Some(0));
    }

    /// Trace tree:
    ///   traces[0]: t1→tAA         [0]           ← call tree only; no logs
    ///
    /// (no logs → empty `hosts`)
    #[test]
    fn no_logs_returns_empty_hosts() {
        let traces = vec![trace_row(addr_tail(1), addr_tail(0xAA), vec![0])];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&[], &traces);
        assert!(hosts.is_empty());
    }

    /// Trace tree:
    ///   traces[0]: t1→token_a     [0]           ← callee is token_a
    ///
    /// log  5: token_b (emitter not in trace callees → host `None`)
    #[test]
    fn unmatched_log_address_returns_none_host() {
        let token_a = addr_tail(0xAA);
        let token_b = addr_tail(0xBB);
        let traces = vec![trace_row(addr_tail(1), token_a, vec![0])];
        let logs = vec![erc20_transfer_log(token_b, addr_tail(10), addr_tail(11), 100, 5)];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts[0], None);
    }

    /// Trace tree:
    ///   traces[0]: t1→token       [0]
    ///
    /// log  3: token
    /// log  7: token
    /// log 12: token
    #[test]
    fn unique_callee_multiple_logs_all_same_host() {
        let token = addr_tail(0xAA);
        let traces = vec![trace_row(addr_tail(1), token, vec![0])];
        let logs = vec![
            erc20_transfer_log(token, addr_tail(10), addr_tail(11), 100, 3),
            erc20_transfer_log(token, addr_tail(11), addr_tail(12), 200, 7),
            erc20_transfer_log(token, addr_tail(12), addr_tail(10), 300, 12),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(0), Some(0), Some(0)]);
    }

    /// Trace tree:
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t1→kiz       [0]            ← shallow kiz (sibling index 0)
    ///     traces[2]: t1→t3      [1]
    ///       traces[3]: t3→kiz    [1,0]          ← deeper kiz
    ///
    /// log  0: kiz (starts at index 0 — no earlier discriminator)
    /// log  5: kiz (still ambiguous → both shallowest `traces[1]`)
    #[test]
    fn dup_log_at_log_index_zero_no_discriminator() {
        let kiz = addr_tail(0x77);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(1), kiz, vec![0]),
            trace_row(addr_tail(1), addr_tail(3), vec![1]),
            trace_row(addr_tail(3), kiz, vec![1, 0]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 0),
            erc20_transfer_log(kiz, addr_tail(11), addr_tail(10), 200, 5),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts[0], Some(1));
        assert_eq!(hosts[1], Some(1));
    }

    // ----- Duplicate callees without discriminators -------------------------

    /// Trace tree:
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→kiz       [0]            ← shallowest kiz
    ///     traces[2]: t2→t3      [1]
    ///       traces[3]: t3→kiz     [1,0]
    ///       traces[4]: t3→t4     [1,1]
    ///         traces[5]: t4→kiz  [1,1,0]        ← deepest kiz
    ///
    /// log 10: kiz
    /// log 20: kiz
    /// log 30: kiz
    /// (no discriminators → all map to `traces[1]`)
    #[test]
    fn three_dup_no_discriminator_all_shallowest() {
        let kiz = addr_tail(0x77);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), kiz, vec![0]),
            trace_row(addr_tail(2), addr_tail(3), vec![1]),
            trace_row(addr_tail(3), kiz, vec![1, 0]),
            trace_row(addr_tail(3), addr_tail(4), vec![1, 1]),
            trace_row(addr_tail(4), kiz, vec![1, 1, 0]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 10),
            erc20_transfer_log(kiz, addr_tail(11), addr_tail(12), 200, 20),
            erc20_transfer_log(kiz, addr_tail(12), addr_tail(10), 300, 30),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(1), Some(1), Some(1)]);
    }

    /// Trace tree (borrow then repay, same token callee twice):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→t3       [0]            ← first hop into pool chain
    ///       traces[2]: t3→kiz    [0,0]          ← borrow‑side kiz
    ///     traces[3]: t2→t1      [1]            ← sibling call back to user
    ///     traces[4]: t2→t3      [2]            ← second hop (repay path)
    ///       traces[5]: t3→kiz    [2,0]         ← repay‑side kiz (deeper index)
    ///
    /// log  5: kiz
    /// log 15: kiz
    /// (no discriminator between duplicate kiz logs → both `traces[2]` shallowest on branch)
    #[test]
    fn flash_loan_borrow_repay_no_discriminator_both_shallowest() {
        let kiz = addr_tail(0x77);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), addr_tail(3), vec![0]),
            trace_row(addr_tail(3), kiz, vec![0, 0]),
            trace_row(addr_tail(2), addr_tail(1), vec![1]),
            trace_row(addr_tail(2), addr_tail(3), vec![2]),
            trace_row(addr_tail(3), kiz, vec![2, 0]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(3), addr_tail(1), 1000, 5),
            erc20_transfer_log(kiz, addr_tail(1), addr_tail(3), 1005, 15),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(2), Some(2)]);
    }

    // ----- Duplicate callees with discriminators ----------------------------

    /// Trace tree (three sibling calls from `t2`):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→token     [0]
    ///     traces[2]: t2→unique    [1]           ← middle discriminator
    ///     traces[3]: t2→token     [2]
    ///
    /// log  5: token (first sibling)
    /// log  8: unique (splits the window)
    /// log 12: token (second sibling → deeper trace row)
    #[test]
    fn sequential_sibling_calls_middle_discriminator_splits_correctly() {
        let token = addr_tail(0x77);
        let unique = addr_tail(0xAA);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), token, vec![0]),
            trace_row(addr_tail(2), unique, vec![1]),
            trace_row(addr_tail(2), token, vec![2]),
        ];
        let logs = vec![
            erc20_transfer_log(token, addr_tail(10), addr_tail(11), 100, 5),
            erc20_transfer_log(unique, addr_tail(10), addr_tail(11), 50, 8),
            erc20_transfer_log(token, addr_tail(12), addr_tail(13), 200, 12),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(1), Some(2), Some(3)]);
    }

    /// Trace tree:
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→t3       [0]
    ///       traces[2]: t3→kiz    [0,0]
    ///       traces[3]: t3→disc_a [0,1]         ← branch‑1 discriminator
    ///     traces[4]: t2→t4       [1]
    ///       traces[5]: t4→disc_b [1,0]         ← branch‑2 discriminator
    ///       traces[6]: t4→kiz    [1,1]
    ///
    /// log  5: kiz (branch 1, before `disc_a`)
    /// log  8: disc_a
    /// log 12: disc_b
    /// log 15: kiz (branch 2, after `disc_b`)
    #[test]
    fn both_branches_discriminators_clean_split() {
        let kiz = addr_tail(0x77);
        let disc_a = addr_tail(0xA0);
        let disc_b = addr_tail(0xB0);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), addr_tail(3), vec![0]),
            trace_row(addr_tail(3), kiz, vec![0, 0]),
            trace_row(addr_tail(3), disc_a, vec![0, 1]),
            trace_row(addr_tail(2), addr_tail(4), vec![1]),
            trace_row(addr_tail(4), disc_b, vec![1, 0]),
            trace_row(addr_tail(4), kiz, vec![1, 1]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 5),
            erc20_transfer_log(disc_a, addr_tail(10), addr_tail(11), 50, 8),
            erc20_transfer_log(disc_b, addr_tail(12), addr_tail(13), 60, 12),
            erc20_transfer_log(kiz, addr_tail(12), addr_tail(13), 200, 15),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(2), Some(3), Some(5), Some(6)]);
    }

    /// Trace tree (same `token_x` on two pool branches; `token_y` / `token_z` discriminate):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→t3       [0]
    ///       traces[2]: t3→token_x [0,0]
    ///       traces[3]: t3→token_y [0,1]        ← pool‑A auxiliary token
    ///     traces[4]: t2→t4       [1]
    ///       traces[5]: t4→token_x [1,0]
    ///       traces[6]: t4→token_z [1,1]        ← pool‑B auxiliary token
    ///
    /// log  5: token_x (pool A)
    /// log  6: token_y (discriminator A)
    /// log 15: token_z (discriminator B)
    /// log 16: token_x (pool B — second `token_x` frame)
    #[test]
    fn aggregator_two_pools_same_token_split_by_swap_logs() {
        let token_x = addr_tail(0x77);
        let token_y = addr_tail(0xAA);
        let token_z = addr_tail(0xBB);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), addr_tail(3), vec![0]),
            trace_row(addr_tail(3), token_x, vec![0, 0]),
            trace_row(addr_tail(3), token_y, vec![0, 1]),
            trace_row(addr_tail(2), addr_tail(4), vec![1]),
            trace_row(addr_tail(4), token_x, vec![1, 0]),
            trace_row(addr_tail(4), token_z, vec![1, 1]),
        ];
        let logs = vec![
            erc20_transfer_log(token_x, addr_tail(10), addr_tail(11), 100, 5),
            erc20_transfer_log(token_y, addr_tail(10), addr_tail(11), 50, 6),
            erc20_transfer_log(token_z, addr_tail(12), addr_tail(13), 30, 15),
            erc20_transfer_log(token_x, addr_tail(12), addr_tail(13), 80, 16),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(2), Some(3), Some(6), Some(5)]);
    }

    /// Trace tree (same as above pattern but `token_y` call ordered before `token_x` under `t3`):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→t3       [0]
    ///       traces[2]: t3→token_y [0,0]        ← discriminator log first
    ///       traces[3]: t3→token_x [0,1]
    ///     traces[4]: t2→t4       [1]
    ///       traces[5]: t4→token_z [1,0]
    ///       traces[6]: t4→token_x [1,1]
    ///
    /// log  5: token_y
    /// log  6: token_x (first pool’s `token_x`)
    /// log 15: token_z
    /// log 16: token_x (second pool)
    #[test]
    fn aggregator_two_pools_disc_fires_before_dup_log() {
        let token_x = addr_tail(0x77);
        let token_y = addr_tail(0xAA);
        let token_z = addr_tail(0xBB);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), addr_tail(3), vec![0]),
            trace_row(addr_tail(3), token_y, vec![0, 0]),
            trace_row(addr_tail(3), token_x, vec![0, 1]),
            trace_row(addr_tail(2), addr_tail(4), vec![1]),
            trace_row(addr_tail(4), token_z, vec![1, 0]),
            trace_row(addr_tail(4), token_x, vec![1, 1]),
        ];
        let logs = vec![
            erc20_transfer_log(token_y, addr_tail(10), addr_tail(11), 50, 5),
            erc20_transfer_log(token_x, addr_tail(10), addr_tail(11), 100, 6),
            erc20_transfer_log(token_z, addr_tail(12), addr_tail(13), 30, 15),
            erc20_transfer_log(token_x, addr_tail(12), addr_tail(13), 80, 16),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(2), Some(3), Some(5), Some(6)]);
    }

    // ----- Deeper structural tests ------------------------------------------

    /// Trace tree:
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→kiz       [0]            ← kiz from t2 (branch 1)
    ///     traces[2]: t2→t3       [1]            ← branch 2 outer frame
    ///       traces[3]: t3→helper  [1,0]          ← exclusive discriminator (depth 2)
    ///       traces[4]: t3→kiz     [1,1]          ← kiz from t3 (branch 2)
    ///
    /// log  5: kiz (t2, branch 1 — before any discriminator)
    /// log  9: helper (branch‑2 exclusive discriminator)
    /// log 12: kiz (t3, branch 2 — after discriminator)
    #[test]
    fn discriminator_inside_callee_subtree_anchors_deep_kiz() {
        let kiz = addr_tail(0x77);
        let helper = addr_tail(0xCC);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), kiz, vec![0]),
            trace_row(addr_tail(2), addr_tail(3), vec![1]),
            trace_row(addr_tail(3), helper, vec![1, 0]),
            trace_row(addr_tail(3), kiz, vec![1, 1]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 5),
            erc20_transfer_log(helper, addr_tail(10), addr_tail(11), 30, 9),
            erc20_transfer_log(kiz, addr_tail(12), addr_tail(13), 200, 12),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(1), Some(3), Some(4)]);
    }

    /// vmTrace needed – delegatecall makes the implementation’s log address
    /// never appear as a callee in the trace list.
    ///
    /// Trace tree:
    ///   traces[0]: t1→proxy       [0]           ← only proxy is a callee
    ///
    /// log  3: impl (log emitter not present as `to` in traces → host `None`)
    #[test]
    fn delegatecall_impl_log_address_mismatch_returns_none() {
        let proxy = addr_tail(0xEE);
        let impl_contract = addr_tail(0xFF);
        let traces = vec![trace_row(addr_tail(1), proxy, vec![0])];
        let logs = vec![erc20_transfer_log(
            impl_contract,
            addr_tail(10),
            addr_tail(11),
            500,
            3,
        )];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts[0], None);
    }

    // -------------------------------------------------------------------------
    // Additional edge cases (new)
    // -------------------------------------------------------------------------

    /// Two identical callees at the **same depth** with **no** discriminator.
    /// Without vmTrace the algorithm cannot decide; the conservative fallback
    /// is to assign to the **first** callee (lower trace index).
    ///
    /// **`vmTrace` needed** – only the actual execution order (e.g. which
    /// internal call executed which log) can resolve this ambiguity.
    ///
    /// Trace tree (two sibling calls to the same callee):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→kiz       [0]            ← first kiz (same depth)
    ///     traces[2]: t2→kiz       [1]            ← second kiz (same depth)
    ///
    /// log  5: kiz
    /// log 10: kiz
    /// (no ordering discriminator → both map to first callee `traces[1]`)
    #[test]
    fn same_depth_dup_callee_no_discriminator_assigns_to_first() {
        let kiz = addr_tail(0x77);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), kiz, vec![0]), // first kiz
            trace_row(addr_tail(2), kiz, vec![1]), // second kiz, same depth
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 5),
            erc20_transfer_log(kiz, addr_tail(11), addr_tail(12), 200, 10),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        // Both logs collapse to the first callee (index 1) – conservative but ambiguous.
        assert_eq!(hosts, vec![Some(1), Some(1)]);
    }

    /// A single log that belongs to **both** possible callees according to the
    /// window heuristic (rare but possible when discriminators overlap).
    /// The algorithm must pick the **shallowest** (or first) to avoid false depth‑bias.
    ///
    /// Trace tree:
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→kiz       [0]     <- Why isnt there a log ? first kiz log shoudnt be there ?
    ///     traces[2]: t2→disc      [1]           ← splits kiz siblings
    ///     traces[3]: t2→kiz       [2]     <- second kiz log shoundlt be there ?
    ///
    /// log  8: disc
    /// log 10: kiz (index 10 falls in both kiz windows → shallowest `traces[1]`)
    #[test]
    fn log_falls_into_two_windows_pick_shallowest() {
        let kiz = addr_tail(0x77);
        let disc = addr_tail(0xAA);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), kiz, vec![0]),
            trace_row(addr_tail(2), disc, vec![1]),
            trace_row(addr_tail(2), kiz, vec![2]),
        ];
        let logs = vec![
            erc20_transfer_log(disc, addr_tail(10), addr_tail(11), 50, 8),
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 10),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        // Log at index 10: both kiz candidates have windows that contain 10.
        // Shallowest (trace index 1) is chosen.
        assert_eq!(hosts[1], Some(1));
    }

    /// Logs emitted from the same contract but **outside** any known callee
    /// (e.g. from a `CREATE2` factory). The host must be `None`.
    ///
    /// Trace tree:
    ///   traces[0]: t1→t2          [0]
    ///
    /// log  5: external (emitter never called in this trace tree)
    #[test]
    fn log_from_contract_not_in_call_tree_returns_none() {
        let external = addr_tail(0x99);
        let traces = vec![trace_row(addr_tail(1), addr_tail(2), vec![0])];
        let logs = vec![erc20_transfer_log(external, addr_tail(10), addr_tail(11), 100, 5)];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts[0], None);
    }

    /// Very deep recursion (depth > 10) with the same callee repeated.
    /// The algorithm must not overflow or become exponential.
    ///
    /// Trace tree (repeated pattern; 10 cycles → depth 20, indices 0..=20):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→kiz       [0]            ← shallowest kiz (only safe host)
    ///       traces[2]: kiz→t2     [0,0]
    ///         traces[3]: t2→kiz   [0,0,0]
    ///           … (alternating t2→kiz / kiz→t2, path grows by two indices each cycle)
    ///
    /// log  0,10,20,30,40: kiz (no discriminators → all `traces[1]`)
    #[test]
    fn deep_recursive_same_callee_no_discriminator() {
        let kiz = addr_tail(0x77);
        let mut traces = vec![trace_row(addr_tail(1), addr_tail(2), vec![])];
        // Build a chain: 2 -> kiz -> 2 -> kiz -> ... (depth 20)
        let mut path = vec![];
        for _i in 0..10 {
            traces.push(trace_row(addr_tail(2), kiz, path.clone()));
            path.push(0);
            traces.push(trace_row(kiz, addr_tail(2), path.clone()));
            path.push(0);
        }
        let logs = (0..5)
            .map(|i| erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, i * 10))
            .collect::<Vec<_>>();
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        // All logs go to the shallowest kiz (trace index 1)
        assert!(hosts.iter().all(|&h| h == Some(1)));
    }

    /// Logs with **gaps** in log_index (e.g. 5, 100, 200) must still be correctly
    /// ordered and windows must be built using the actual index values, not sequence.
    ///
    /// Trace tree (same shape as `sequential_sibling_calls_middle_discriminator_splits_correctly`):
    ///   traces[0]: t1→t2          []
    ///     traces[1]: t2→kiz       [0]
    ///     traces[2]: t2→unique    [1]
    ///     traces[3]: t2→kiz       [2]
    ///
    /// log    5: kiz
    /// log  100: unique (large gap in `log_index` on purpose)
    /// log  200: kiz
    #[test]
    fn non_contiguous_log_indices_preserve_order() {
        let kiz = addr_tail(0x77);
        let unique = addr_tail(0xAA);
        let traces = vec![
            trace_row(addr_tail(1), addr_tail(2), vec![]),
            trace_row(addr_tail(2), kiz, vec![0]),
            trace_row(addr_tail(2), unique, vec![1]),
            trace_row(addr_tail(2), kiz, vec![2]),
        ];
        let logs = vec![
            erc20_transfer_log(kiz, addr_tail(10), addr_tail(11), 100, 5),
            erc20_transfer_log(unique, addr_tail(10), addr_tail(11), 50, 100),
            erc20_transfer_log(kiz, addr_tail(12), addr_tail(13), 200, 200),
        ];
        let (_, _, hosts) = subtree_bounds_and_log_hosts(&logs, &traces);
        assert_eq!(hosts, vec![Some(1), Some(2), Some(3)]);
    }

    // -------------------------------------------------------------------------
    // Sort‑triple unit tests (unchanged, just added missing ones)
    // -------------------------------------------------------------------------

    /// Sort key `(anchor, phase, tie_break)` only — no call trace / logs.
    #[test]
    fn sort_triple_orders_trace_before_log_at_anchor_zero() {
        assert!((0u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32) < (0u32, PHASE_LOG, 0u32));
    }

    /// Sort key `(anchor, phase, tie_break)` only — no call trace / logs.
    #[test]
    fn sort_triple_interleaves_trace_log_at_nonzero_anchor() {
        assert!((1u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32) < (1u32, PHASE_LOG, 0u32));
        assert!((1u32, PHASE_LOG, 0u32) < (2u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 1u32));
    }

    /// Sort key `(anchor, phase, tie_break)` only — no call trace / logs.
    #[test]
    fn trace_after_left_subtree_sorts_after_log_at_same_anchor() {
        assert!((3u32, PHASE_LOG, 0u32) < (3u32, PHASE_TRACE_AFTER_LEFT_SUBTREE, 0u32));
        assert!((3u32, PHASE_TRACE_AFTER_LEFT_SUBTREE, 0u32) < (4u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 1u32));
    }

    // Additional sort‑triple tests for completeness
    /// Sort key `(anchor, phase, tie_break)` only — no call trace / logs.
    #[test]
    fn sort_triple_same_anchor_different_phase() {
        assert_eq!(
            (5u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32).cmp(&(5u32, PHASE_LOG, 0u32)),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            (5u32, PHASE_LOG, 0u32).cmp(&(5u32, PHASE_TRACE_AFTER_LEFT_SUBTREE, 0u32)),
            std::cmp::Ordering::Less
        );
    }

    /// Sort key `(anchor, phase, tie_break)` only — no call trace / logs.
    #[test]
    fn sort_triple_same_phase_different_anchor() {
        assert!((2u32, PHASE_LOG, 0u32) < (3u32, PHASE_LOG, 0u32));
        assert!((10u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32) > (5u32, PHASE_TRACE_BEFORE_SUBTREE_LOG, 0u32));
    }
}