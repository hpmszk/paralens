use ahash::AHashMap;
use alloy_primitives::Address;

use crate::reconstruction::boundary::{RawLog, RawTrace};

// Fallback helpers for legacy/no-attribution movement reconstruction.
//
// Production reconstruction uses `AttributedLog.frame_index` and `ExecutionFrame.trace_address`
// as canonical structure. These helpers intentionally remain heuristic and must not be used to
// derive frame identity when `AttributedTransaction` is available.

pub(crate) fn trace_callee(t: &RawTrace) -> Option<Address> {
    t.to.or(t.created_address).filter(|a| !a.is_zero())
}

pub(crate) fn host_raw_trace_index_shallowest(log: &RawLog, traces: &[RawTrace]) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (i, t) in traces.iter().enumerate() {
        if trace_callee(t) != Some(log.address) {
            continue;
        }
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

pub(crate) fn host_raw_trace_index_windowed(
    log: &RawLog,
    traces: &[RawTrace],
    sub_min: &[Option<u32>],
    sub_max: &[Option<u32>],
) -> Option<usize> {
    let li = log.log_index;
    let mut best: Option<(usize, usize, u32)> = None;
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
        let width = mx.unwrap().saturating_sub(mn.unwrap());
        let better = match best {
            None => true,
            Some((bi, bd, bw)) => {
                depth > bd || (depth == bd && (width < bw || (width == bw && i < bi)))
            }
        };
        if better {
            best = Some((i, depth, width));
        }
    }
    best.map(|(i, _, _)| i)
}

pub(crate) fn compute_subtree_bounds(
    raw_logs: &[RawLog],
    hosts_p1: &[Option<usize>],
    traces: &[RawTrace],
) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let n = traces.len();
    let mut sub_min: Vec<Option<u32>> = vec![None; n];
    let mut sub_max: Vec<Option<u32>> = vec![None; n];

    let mut callee_dup_count: AHashMap<Address, usize> = AHashMap::new();
    for t in traces {
        if let Some(c) = trace_callee(t) {
            *callee_dup_count.entry(c).or_insert(0) += 1;
        }
    }

    fn propagate_up(
        li: u32,
        hi: usize,
        traces: &[RawTrace],
        sub_min: &mut [Option<u32>],
        sub_max: &mut [Option<u32>],
    ) {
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

    for (log, &host_opt) in raw_logs.iter().zip(hosts_p1.iter()) {
        let Some(hi) = host_opt else { continue };
        if hi >= n || callee_dup_count.get(&log.address).copied() != Some(1) {
            continue;
        }
        propagate_up(log.log_index, hi, traces, &mut sub_min, &mut sub_max);
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| traces[i].trace_address.len());
    for &i in &order {
        let ai = traces[i].trace_address.as_slice();
        if ai.is_empty() {
            continue;
        }
        let parent_path: &[u32] = &ai[0..ai.len() - 1];
        let Some(pi) = traces
            .iter()
            .position(|t| t.trace_address.as_slice() == parent_path)
        else {
            continue;
        };
        if let (Some(pmn), Some(pmx)) = (sub_min[pi], sub_max[pi]) {
            sub_min[i] = Some(sub_min[i].map_or(pmn, |m| m.min(pmn)));
            sub_max[i] = Some(sub_max[i].map_or(pmx, |m| m.max(pmx)));
        }
    }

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
            traces[a]
                .trace_address
                .len()
                .cmp(&traces[b].trace_address.len())
                .then_with(|| a.cmp(&b))
        });
        let shallowest = candidates[0];

        let mut placed = false;
        for &hi in &candidates {
            let fits = match (sub_min[hi], sub_max[hi]) {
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

        let target = candidates
            .iter()
            .copied()
            .filter(|&i| sub_max[i].map_or(false, |mx| mx < li))
            .max_by(|&a, &b| {
                sub_max[a].unwrap().cmp(&sub_max[b].unwrap()).then_with(|| {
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

pub(crate) const PHASE_TRACE_BEFORE_SUBTREE_LOG: u8 = 0;
pub(crate) const PHASE_LOG: u8 = 1;
pub(crate) const PHASE_TRACE_AFTER_LEFT_SUBTREE: u8 = 2;

pub(crate) type SortTriple = (u32, u8, u32);

pub(crate) fn subtree_bounds_and_log_hosts(
    raw_logs: &[RawLog],
    traces: &[RawTrace],
) -> (Vec<Option<u32>>, Vec<Option<u32>>, Vec<Option<usize>>) {
    let hosts_p1: Vec<Option<usize>> = raw_logs
        .iter()
        .map(|log| host_raw_trace_index_shallowest(log, traces))
        .collect();
    let (sub_min, sub_max) = compute_subtree_bounds(raw_logs, &hosts_p1, traces);
    let hosts_p2: Vec<Option<usize>> = raw_logs
        .iter()
        .map(|log| host_raw_trace_index_windowed(log, traces, &sub_min, &sub_max))
        .collect();
    (sub_min, sub_max, hosts_p2)
}

pub(crate) fn min_log_index_for_contract(
    traces: &[RawTrace],
    raw_logs: &[RawLog],
    i: usize,
) -> Option<u32> {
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

pub(crate) fn trace_sort_triple(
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
