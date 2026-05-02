//! `RoundTrip` detection (`docs/motifs.md` §6.6, §7.5).

use std::collections::BTreeMap;

use alloy_primitives::{Address, I256, Sign, U256};

use crate::enrichment::TransferRef;
use crate::execution_graph::cluster::ClusterId;

use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::ClusterView;
use crate::motifs::types::{
    AmbiguityReason, ClusterSpan, TopologySignature, TopologicalMotif, TransferIndex,
};
use crate::reconstruction::AssetId;

const MAX_ROUND_TRIP_K: usize = 16;
const INF_COST: u64 = u64::MAX / 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Inflow,
    Outflow,
}

#[derive(Clone, Debug)]
struct FlowRecord {
    cluster: ClusterId,
    amount: U256,
    direction: Direction,
    frame_min: usize,
    transfer_ref: TransferRef,
}

fn round_trip_delta(amount_returned: U256, amount_received: U256) -> I256 {
    let (sign, abs) = if amount_returned >= amount_received {
        (Sign::Positive, amount_returned - amount_received)
    } else {
        (Sign::Negative, amount_received - amount_returned)
    };
    I256::checked_from_sign_and_abs(sign, abs).expect("RoundTrip delta fits I256")
}

fn min_cost_perfect_matching(cost: &[Vec<u64>], size: usize) -> Option<(u64, Vec<(usize, usize)>)> {
    if size == 0 {
        return Some((0, Vec::new()));
    }
    let mut dp = vec![vec![u64::MAX; 1usize << size]; size + 1];
    let mut back: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; 1usize << size]; size + 1];
    dp[0][0] = 0;

    for i in 0..size {
        for mask in 0usize..(1usize << size) {
            if mask.count_ones() as usize != i {
                continue;
            }
            let base = dp[i][mask];
            if base == u64::MAX {
                continue;
            }
            for j in 0..size {
                if mask & (1 << j) != 0 {
                    continue;
                }
                let cij = cost[i][j];
                if cij >= INF_COST {
                    continue;
                }
                let nmask = mask | (1 << j);
                let nc = base.saturating_add(cij);
                if nc < dp[i + 1][nmask] {
                    dp[i + 1][nmask] = nc;
                    back[i + 1][nmask] = Some((j, mask));
                }
            }
        }
    }

    let mut best_mask = None;
    let mut best_c = u64::MAX;
    for mask in 0usize..(1usize << size) {
        if mask.count_ones() as usize != size {
            continue;
        }
        let c = dp[size][mask];
        if c < best_c {
            best_c = c;
            best_mask = Some(mask);
        }
    }

    let final_mask = best_mask?;
    let mut pairs = Vec::with_capacity(size);
    let mut mask = final_mask;
    let mut i = size;
    while i > 0 {
        let (j, pmask) = back[i][mask]?;
        pairs.push((i - 1, j));
        mask = pmask;
        i -= 1;
    }
    pairs.reverse();
    Some((best_c, pairs))
}

fn solve_group(
    inflows: &[FlowRecord],
    outflows: &[FlowRecord],
    adj: &CausalAdjacency,
    views: &BTreeMap<ClusterId, ClusterView<'_>>,
    counterparty: Address,
    asset: AssetId,
) -> Result<Vec<TopologicalMotif>, TopologicalMotif> {
    let n = inflows.len();
    let m = outflows.len();
    let k = n.max(m);
    if k > MAX_ROUND_TRIP_K {
        return Err(ambiguous_excessive(
            views,
            counterparty,
            asset,
            inflows,
            outflows,
        ));
    }

    let size = k;
    let mut cost = vec![vec![INF_COST; size]; size];
    for i in 0..n {
        for j in 0..m {
            let inf = &inflows[i];
            let outf = &outflows[j];
            if outf.frame_min > inf.frame_min && adj.path_exists_any(inf.cluster, outf.cluster) {
                let d = inf.amount.abs_diff(outf.amount);
                cost[i][j] = d.try_into().unwrap_or(u64::MAX).min(INF_COST - 1);
            }
        }
    }
    for i in 0..n {
        for j in m..size {
            cost[i][j] = 0;
        }
    }
    for i in n..size {
        for j in 0..size {
            cost[i][j] = 0;
        }
    }

    let Some((_, raw_pairs)) = min_cost_perfect_matching(&cost, size) else {
        return Ok(Vec::new());
    };

    let mut motifs = Vec::new();
    for (i, j) in raw_pairs {
        if i >= n || j >= m {
            continue;
        }
        let inf = &inflows[i];
        let outf = &outflows[j];
        if outf.frame_min <= inf.frame_min || !adj.path_exists_any(inf.cluster, outf.cluster) {
            continue;
        }

        let c_recv = inf.cluster;
        let c_ret = outf.cluster;
        let f_recv = views[&c_recv].frame_span.0;
        let f_ret = views[&c_ret].frame_span.0;
        debug_assert!(f_recv <= f_ret, "I4.6: frame_min ordering");

        let delta = round_trip_delta(outf.amount, inf.amount);

        let interior = adj
            .shortest_path_len_clusters(inf.cluster, outf.cluster)
            .map(|e| e.saturating_sub(1))
            .unwrap_or(0);

        let mut span_ids = vec![c_recv, c_ret];
        span_ids.sort_by_key(|id| views[id].frame_span.0);

        motifs.push(TopologicalMotif::RoundTrip {
            span: ClusterSpan::Multi(span_ids),
            actor_set: views[&c_recv].actor_set.clone(),
            counterparty,
            asset,
            amount_received: inf.amount,
            amount_returned: outf.amount,
            delta,
            interior_cluster_count: interior,
            transfer_refs: vec![inf.transfer_ref, outf.transfer_ref],
        });
    }

    Ok(motifs)
}

fn ambiguous_excessive(
    views: &BTreeMap<ClusterId, ClusterView<'_>>,
    counterparty: Address,
    asset: AssetId,
    inflows: &[FlowRecord],
    outflows: &[FlowRecord],
) -> TopologicalMotif {
    let cid = inflows
        .first()
        .map(|r| r.cluster)
        .or_else(|| outflows.first().map(|r| r.cluster))
        .expect("non-empty group");

    let primary = views[&cid].actor_set.primary;
    let mut participating = std::collections::BTreeSet::new();
    participating.insert(primary);
    participating.insert(counterparty);

    TopologicalMotif::AmbiguousFlow {
        span: ClusterSpan::Single(cid),
        actor_set: views[&cid].actor_set.clone(),
        signature: TopologySignature {
            hash: alloy_primitives::B256::ZERO,
            shape_descriptor: "excessive_round_trip".into(),
        },
        reason: AmbiguityReason::ExcessiveRoundTripCardinality,
        participating_addresses: participating,
        asset_set: [asset].into_iter().collect(),
        transfer_count: inflows.len() + outflows.len(),
    }
}

pub fn detect_round_trips(
    views: &BTreeMap<ClusterId, ClusterView<'_>>,
    index: &TransferIndex<'_>,
    adj: &CausalAdjacency,
) -> Vec<TopologicalMotif> {
    let mut flow_index: BTreeMap<(Address, Address, AssetId), Vec<FlowRecord>> = BTreeMap::new();

    for (cluster_id, view) in views {
        let actor_key = if view.actor_set.is_intermediated {
            index.root_eoa()
        } else {
            view.actor_set.primary
        };
        for t in view.to_primary.iter().filter(|t| !t.mint_flag && !t.burn_flag) {
            flow_index
                .entry((actor_key, t.from_storage_owner(), t.transfer.asset))
                .or_default()
                .push(FlowRecord {
                    cluster: *cluster_id,
                    amount: t.transfer.amount,
                    direction: Direction::Inflow,
                    frame_min: view.frame_span.0,
                    transfer_ref: t.ref_,
                });
        }
        for t in view.from_primary.iter().filter(|t| !t.mint_flag && !t.burn_flag) {
            flow_index
                .entry((actor_key, t.to_storage_owner(), t.transfer.asset))
                .or_default()
                .push(FlowRecord {
                    cluster: *cluster_id,
                    amount: t.transfer.amount,
                    direction: Direction::Outflow,
                    frame_min: view.frame_span.0,
                    transfer_ref: t.ref_,
                });
        }
    }

    let mut motifs = Vec::new();

    for ((actor_key, counterparty, asset), records) in flow_index {
        let mut inflows: Vec<_> = records
            .iter()
            .filter(|r| r.direction == Direction::Inflow)
            .cloned()
            .collect();
        let mut outflows: Vec<_> = records
            .iter()
            .filter(|r| r.direction == Direction::Outflow)
            .cloned()
            .collect();
        inflows.sort_by_key(|r| (r.frame_min, r.transfer_ref.0));
        outflows.sort_by_key(|r| (r.frame_min, r.transfer_ref.0));

        if inflows.is_empty() || outflows.is_empty() {
            continue;
        }

        let _ = actor_key;
        match solve_group(&inflows, &outflows, adj, views, counterparty, asset) {
            Ok(ms) => motifs.extend(ms),
            Err(m) => motifs.push(m),
        }
    }

    motifs
}
