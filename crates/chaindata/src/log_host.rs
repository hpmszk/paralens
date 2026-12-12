use ahash::AHashMap;
use alloy_primitives::Address;

use crate::boundary::{RawLog, RawTrace};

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
            .filter(|&i| sub_max[i].is_some_and(|mx| mx < li))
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

/// Per-trace subtree log bounds (min, max) and each log's host trace index.
pub(crate) type LogHostLayout = (Vec<Option<u32>>, Vec<Option<u32>>, Vec<Option<usize>>);

pub(crate) fn subtree_bounds_and_log_hosts(
    raw_logs: &[RawLog],
    traces: &[RawTrace],
) -> LogHostLayout {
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
