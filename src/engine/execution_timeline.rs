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
//! | Source | primary_key | secondary_key |
//! |--------|-------------|---------------|
//! | TxValue | `0` | `0` |
//! | Log | `log_index << 1` (even) | `log_index` |
//! | Trace (has subtree logs) | `(min_subtree_log << 1).saturating_sub(1)` (odd) | `trace_raw_index` |
//! | Trace (no subtree logs) | `(left_sibling_max_log << 1) + 1` (odd) | `trace_raw_index` |
//!
//! ## Two-pass host assignment
//!
//! **Pass 1** — callee-address match, prefer deepest + latest index (original heuristic).
//! **Pass 2** — additionally require `log_index ∈ [subtree_min, subtree_max]` of the
//! candidate trace. Disambiguates same-contract multiple-call transactions.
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
    for log in &raw.logs {
        if let Some((pm, host)) = try_log_movement(log, &raw.traces) {
            let li = pm.log_index.unwrap_or(0);
            lines.push((li, format!("  log_index={li} host={host:?} depth={}", pm.call_depth)));
        }
    }
    lines.sort_by_key(|(k, _)| *k);
    for (_, line) in lines { eprintln!("{line}"); }
    eprintln!("MERGED EVENT STREAM:");
    for m in movements {
        let src = match m.movement_source { MovementSource::Trace => "Trace", MovementSource::Log => "Log" };
        eprintln!(
            "  ex={} src={src} depth={} origin={:?} log_index={:?} trace_idx={:?}",
            m.execution_index, m.host_trace_depth, m.origin, m.log_index, m.trace_raw_index,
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
}

fn trace_path_wire(path: &[u32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(path.len() * 4);
    for n in path { v.extend_from_slice(&n.to_be_bytes()); }
    v
}

// ── host resolution (pass 1: address match only) ──────────────────────────────

fn host_raw_trace_index(log: &RawLog, traces: &[RawTrace]) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None; // (raw_index, depth)
    for (i, t) in traces.iter().enumerate() {
        let callee = t.to.or(t.created_address).filter(|a| !a.is_zero());
        if callee != Some(log.address) { continue; }
        let depth = t.trace_address.len();
        let better = best.map_or(true, |(bi, bd)| depth > bd || (depth == bd && i > bi));
        if better { best = Some((i, depth)); }
    }
    best.map(|(i, _)| i)
}

// ── host resolution (pass 2: additionally require log_index in execution window)

fn host_raw_trace_index_windowed(
    log: &RawLog,
    traces: &[RawTrace],
    subtree_min: &[Option<u32>],
    subtree_max: &[Option<u32>],
) -> Option<usize> {
    let li = log.log_index;
    // (raw_index, depth, window_match)
    let mut best: Option<(usize, usize, bool)> = None;
    for (i, t) in traces.iter().enumerate() {
        let callee = t.to.or(t.created_address).filter(|a| !a.is_zero());
        if callee != Some(log.address) { continue; }
        let depth = t.trace_address.len();
        let in_window = match (subtree_min[i], subtree_max[i]) {
            (Some(mn), Some(mx)) => li >= mn && li <= mx,
            _ => false,
        };
        let better = match best {
            None => true,
            // Never downgrade: a window-matched candidate beats a non-window one
            Some((_, _, true)) if !in_window => false,
            Some((_, _, false)) if in_window => true,
            // Same window-match status: prefer deeper, then later index
            Some((bi, bd, _)) => depth > bd || (depth == bd && i > bi),
        };
        if better { best = Some((i, depth, in_window)); }
    }
    best.map(|(i, _, _)| i)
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

// ── trace sort keys ───────────────────────────────────────────────────────────

/// For each trace index, compute the primary sort key for its native ETH transfer.
///
/// Algorithm:
/// 1. Initial host assignment (address match only).
/// 2. Compute initial subtree_min/max from those hosts.
/// 3. Refined host assignment (address match + log_index in window).
/// 4. Recompute subtree_min/max with refined hosts.
/// 5. For each trace:
///    - If subtree has logs → key = `(subtree_min << 1).saturating_sub(1)` (place just before first subtree log)
///    - Otherwise → key = `(left_sibling_max << 1) + 1` (place just after last completed-sibling log)
///
/// "Left sibling" of trace[i] = any trace[j] with j < i where j is NOT an ancestor of i.
pub fn build_trace_entry_sort_keys(raw_logs: &[RawLog], traces: &[RawTrace]) -> Vec<u64> {
    let n = traces.len();
    if n == 0 { return Vec::new(); }

    // Pass 1: initial host assignment
    let hosts_p1: Vec<Option<usize>> = raw_logs.iter()
        .map(|log| host_raw_trace_index(log, traces))
        .collect();

    // Subtree bounds from pass-1 hosts
    let (sub_min_p1, sub_max_p1) = compute_subtree_bounds(raw_logs, &hosts_p1, traces);

    // Pass 2: refined host assignment using execution windows
    let hosts_p2: Vec<Option<usize>> = raw_logs.iter()
        .map(|log| host_raw_trace_index_windowed(log, traces, &sub_min_p1, &sub_max_p1))
        .collect();

    // Final subtree bounds from pass-2 hosts
    let (sub_min, sub_max) = compute_subtree_bounds(raw_logs, &hosts_p2, traces);

    // Global max log_index (fallback for traces with no logs anywhere)
    let global_max = raw_logs.iter().map(|l| l.log_index).max();
    let global_fallback: u64 = match global_max {
        Some(m) => ((m as u64) << 1) + 1,
        None => 1,
    };

    let mut sort_keys = vec![global_fallback; n];

    for i in 0..n {
        if let Some(min_log) = sub_min[i] {
            // Trace[i]'s ETH transfer fires at frame entry — BEFORE any log in the subtree.
            // Odd key sitting just below the first log's even key.
            sort_keys[i] = ((min_log as u64) << 1).saturating_sub(1);
        } else {
            // No logs anywhere in trace[i]'s subtree.
            // Place after all "left sibling" traces that have already completed.
            // Left sibling j: j < i AND trace[i].trace_address does NOT start with trace[j].trace_address
            // (i.e., j is not an ancestor of i).
            let i_addr = traces[i].trace_address.as_slice();
            let mut left_sib_max: Option<u32> = None;
            for j in 0..i {
                let j_addr = traces[j].trace_address.as_slice();
                let j_is_ancestor = i_addr.len() > j_addr.len() && i_addr.starts_with(j_addr);
                if !j_is_ancestor {
                    // j completed before i started; include its entire subtree max
                    if let Some(m) = sub_max[j] {
                        left_sib_max = Some(left_sib_max.map_or(m, |cur| cur.max(m)));
                    }
                }
            }
            sort_keys[i] = match left_sib_max {
                Some(m) => ((m as u64) << 1) + 1,
                None => global_fallback,
            };
        }
    }

    sort_keys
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
    })
}

fn try_log_movement(log: &RawLog, traces: &[RawTrace]) -> Option<(PendingMovement, Option<usize>)> {
    if log.topics.len() < 3 { return None; }
    let host = host_raw_trace_index(log, traces);
    let call_depth = host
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
        return Some((PendingMovement {
            from, to, asset: AssetId::Erc1155(log.address, token_id), amount,
            call_depth, origin: MovementOrigin::Erc1155TransferLog,
            log_index: Some(log.log_index), trace_raw_index: None,
            trace_path_for_id: Vec::new(),
        }, host));
    }

    if log.topics[0] != ERC20_TOPIC0 { return None; }
    let from = Address::from_slice(&log.topics[1][12..32]);
    let to   = Address::from_slice(&log.topics[2][12..32]);
    if from.is_zero() && to.is_zero() { return None; }

    if log.topics.len() >= 4 {
        let token_id = U256::from_be_slice(&log.topics[3]);
        return Some((PendingMovement {
            from, to, asset: AssetId::Nft(log.address, token_id),
            amount: U256::from(1u8), call_depth,
            origin: MovementOrigin::Erc721TransferLog,
            log_index: Some(log.log_index), trace_raw_index: None,
            trace_path_for_id: Vec::new(),
        }, host));
    }

    let amount = if log.data.len() >= 32 {
        U256::from_be_slice(&log.data[0..32])
    } else { U256::ZERO };
    if amount == U256::ZERO { return None; }

    Some((PendingMovement {
        from, to, asset: AssetId::Erc20(log.address), amount,
        call_depth, origin: MovementOrigin::Erc20TransferLog,
        log_index: Some(log.log_index), trace_raw_index: None,
        trace_path_for_id: Vec::new(),
    }, host))
}

// ── public entry point ────────────────────────────────────────────────────────

pub fn rebuild_movements(raw: &RawTransaction, require_success: bool) -> Vec<Movement> {
    if require_success && raw.status != TX_STATUS_SUCCESS {
        return Vec::new();
    }
    let h: [u8; 32] = raw.hash.0;
    let traces = &raw.traces;

    // Compute precise entry-time sort keys for all trace frames
    let trace_sort_keys = build_trace_entry_sort_keys(&raw.logs, traces);

    let mut pending: Vec<(u64, u32, PendingMovement)> = Vec::new();

    // TxValue: fires at tx entry, before any call frame (key = 0)
    if raw.value > U256::ZERO {
        if let Some(to) = raw.to {
            if !raw.from.is_zero() && !to.is_zero() {
                pending.push((0, 0, PendingMovement {
                    from: raw.from, to,
                    asset: AssetId::NativeEth, amount: raw.value,
                    call_depth: 0, origin: MovementOrigin::TxValue,
                    log_index: None, trace_raw_index: None,
                    trace_path_for_id: Vec::new(),
                }));
            }
        }
    }

    // Log movements: primary key = log_index << 1 (even — authoritative EVM order).
    // Unanchored logs (no host trace) fall through naturally; their log_index
    // places them correctly in the global stream without special-casing.
    for log in &raw.logs {
        if let Some((pm, _host)) = try_log_movement(log, traces) {
            let li = pm.log_index.unwrap_or(0);
            pending.push(((li as u64) << 1, li, pm));
        }
    }

    // Trace movements: primary key = frame entry position in log-space (odd).
    for (i, trace) in traces.iter().enumerate() {
        if let Some(pm) = try_trace_movement(trace, i) {
            pending.push((trace_sort_keys[i], i as u32, pm));
        }
    }

    // Stable sort: primary key → secondary key (ties broken deterministically)
    pending.sort_by(|(pk1, sk1, _), (pk2, sk2, _)| pk1.cmp(pk2).then(sk1.cmp(sk2)));

    let movements: Vec<Movement> = pending
        .into_iter()
        .enumerate()
        .map(|(execution_index, (_, _, pm))| {
            let wire = encode_asset_wire(&pm.asset);
            let log_ix = pm.log_index.unwrap_or(MOVEMENT_ID_ABSENT);
            let path_wire = trace_path_wire(&pm.trace_path_for_id);
            let movement_id = hash::movement_id(
                &h, pm.origin.to_u8(), log_ix, &path_wire,
                pm.from, pm.to, &wire, pm.amount,
            );
            Movement {
                movement_id,
                from: pm.from, to: pm.to,
                asset: pm.asset, amount: pm.amount,
                execution_index: execution_index as u32,
                call_depth: pm.call_depth,
                origin: pm.origin,
                log_index: pm.log_index,
                trace_raw_index: pm.trace_raw_index,
                movement_source: MovementSource::from(pm.origin),
                host_trace_depth: pm.call_depth as u32,
            }
        })
        .collect();

    if dump_execution_streams_enabled() {
        dump_execution_streams(raw, &movements);
    }
    movements
}