//! Cross-cluster `BinaryExchange` recovery (`docs/motifs.md` §7.4).

use std::collections::{BTreeSet, VecDeque};

use crate::execution_graph::cluster::ClusterId;
use crate::execution_graph::ExecutionGraph;

use crate::motifs::actor_set::ActorSet;
use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif, TransferIndex};
use crate::motifs::detectors::build_ambiguous_flow;

const MAX_RECOVERY_DEPTH: usize = 5;

fn economic_exchange_flow_count(v: &ClusterView<'_>) -> usize {
    let (from_a, to_a, _) = v.exchange_focal_transfers();
    from_a
        .iter()
        .chain(to_a.iter())
        .filter(|t| !t.mint_flag && !t.burn_flag)
        .count()
}

fn intermediates_clean(views: &std::collections::BTreeMap<ClusterId, ClusterView<'_>>, path: &[ClusterId], match_id: ClusterId) -> bool {
    path[1..].iter().all(|&mid| {
        if mid == match_id {
            return false;
        }
        views
            .get(&mid)
            .map(|v| economic_exchange_flow_count(v) == 0)
            .unwrap_or(false)
    })
}

fn recovered_actor_set(base: &ActorSet, root: alloy_primitives::Address) -> ActorSet {
    let mut a = base.clone();
    a.primary = root;
    a.is_intermediated = true;
    a
}

pub fn run_l4_5_recovery(
    motifs: &mut Vec<TopologicalMotif>,
    graph: &ExecutionGraph,
    views: &std::collections::BTreeMap<ClusterId, ClusterView<'_>>,
    causal_adj: &CausalAdjacency,
    index: &TransferIndex<'_>,
) {
    let mut recovered_clusters: BTreeSet<ClusterId> = BTreeSet::new();
    let mut seen_recovery: BTreeSet<(ClusterId, ClusterId, usize, usize)> = BTreeSet::new();

    let outflow_only: Vec<ClusterId> = views
        .iter()
        .filter(|(_, v)| {
            let (from_a, to_a, _) = v.exchange_focal_transfers();
            from_a.len() == 1 && to_a.is_empty() && v.mints.is_empty()
        })
        .map(|(id, _)| *id)
        .collect();

    for c_i in outflow_only {
        let Some(view_i) = views.get(&c_i) else {
            continue;
        };
        let (from_i, to_i, _) = view_i.exchange_focal_transfers();
        if from_i.len() != 1 || !to_i.is_empty() {
            continue;
        }
        let out = from_i[0];
        let asset_out = out.transfer.asset;
        let counterparty_out = out.to_storage_owner();

        let mut local_recovered = false;
        let mut had_blocked_match = false;

        let mut queue: VecDeque<(ClusterId, usize, Vec<ClusterId>)> = VecDeque::new();
        queue.push_back((c_i, 0, vec![c_i]));

        while let Some((current, depth, path)) = queue.pop_front() {
            if depth > MAX_RECOVERY_DEPTH {
                continue;
            }

            for &next in causal_adj.causal_successors(current) {
                let Some(view_next) = views.get(&next) else {
                    continue;
                };

                let (from_n, to_n, _) = view_next.exchange_focal_transfers();
                if to_n.len() == 1 && from_n.is_empty() && view_next.mints.is_empty() {
                    let in_ = to_n[0];
                    let counterparty_in = in_.from_storage_owner();
                    if in_.transfer.asset != asset_out
                        && counterparty_in == counterparty_out
                        && !in_.mint_flag
                        && !in_.burn_flag
                    {
                        if !intermediates_clean(views, &path, next) {
                            had_blocked_match = true;
                        } else if depth < MAX_RECOVERY_DEPTH {
                            let dedup_key = (c_i, next, out.ref_.0, in_.ref_.0);
                            if !seen_recovery.insert(dedup_key) {
                                continue;
                            }

                            let mut all_clusters = path.clone();
                            all_clusters.push(next);

                            debug_assert!(
                                all_clusters.windows(2).all(|w| {
                                    let f0 = graph
                                        .clusters
                                        .iter()
                                        .find(|c| c.id == w[0])
                                        .unwrap()
                                        .frame_span
                                        .0;
                                    let f1 = graph
                                        .clusters
                                        .iter()
                                        .find(|c| c.id == w[1])
                                        .unwrap()
                                        .frame_span
                                        .0;
                                    f0 <= f1
                                }),
                                "I4.13: Multi cluster span ordered by frame_min"
                            );

                            let actor_set = recovered_actor_set(&view_i.actor_set, index.root_eoa());
                            motifs.push(TopologicalMotif::BinaryExchange {
                                span: ClusterSpan::Multi(all_clusters.clone()),
                                actor_set,
                                counterparty: counterparty_out,
                                asset_in: in_.transfer.asset,
                                asset_out,
                                amount_in: in_.transfer.amount,
                                amount_out: out.transfer.amount,
                                transfer_refs: vec![out.ref_, in_.ref_],
                            });
                            debug_assert_ne!(in_.transfer.asset, asset_out, "I4.5");
                            recovered_clusters.extend(all_clusters.iter().copied());
                            local_recovered = true;
                        } else {
                            had_blocked_match = true;
                        }
                    }
                }

                if depth < MAX_RECOVERY_DEPTH {
                    let mut next_path = path.clone();
                    next_path.push(next);
                    queue.push_back((next, depth + 1, next_path));
                }
            }
        }

        if !local_recovered && had_blocked_match {
            let cluster = graph
                .clusters
                .iter()
                .find(|c| c.id == c_i)
                .expect("cluster");
            let view = &views[&c_i];
            motifs.push(build_ambiguous_flow(cluster, view, index, true));
        }
    }

    let inflow_only: Vec<ClusterId> = views
        .iter()
        .filter(|(_, v)| {
            let (from_a, to_a, _) = v.exchange_focal_transfers();
            to_a.len() == 1 && from_a.is_empty() && v.mints.is_empty()
        })
        .map(|(id, _)| *id)
        .collect();

    for c_i in inflow_only {
        let Some(view_i) = views.get(&c_i) else {
            continue;
        };
        let (_, to_i, _) = view_i.exchange_focal_transfers();
        if to_i.len() != 1 {
            continue;
        }
        let in_ = to_i[0];
        if in_.mint_flag || in_.burn_flag {
            continue;
        }
        let asset_in = in_.transfer.asset;
        let counterparty_in = in_.from_storage_owner();

        let mut local_recovered = false;
        let mut had_blocked_match = false;

        let mut queue: VecDeque<(ClusterId, usize, Vec<ClusterId>)> = VecDeque::new();
        queue.push_back((c_i, 0, vec![c_i]));

        while let Some((current, depth, path)) = queue.pop_front() {
            if depth > MAX_RECOVERY_DEPTH {
                continue;
            }

            for &next in causal_adj.causal_successors(current) {
                let Some(view_next) = views.get(&next) else {
                    continue;
                };

                let (from_n, to_n, _) = view_next.exchange_focal_transfers();
                if from_n.len() == 1 && to_n.is_empty() && view_next.mints.is_empty() {
                    let out = from_n[0];
                    let counterparty_out = out.to_storage_owner();
                    if out.transfer.asset != asset_in
                        && counterparty_out == counterparty_in
                        && !out.mint_flag
                        && !out.burn_flag
                    {
                        if !intermediates_clean(views, &path, next) {
                            had_blocked_match = true;
                        } else if depth < MAX_RECOVERY_DEPTH {
                            let dedup_key = (next, c_i, out.ref_.0, in_.ref_.0);
                            if !seen_recovery.insert(dedup_key) {
                                continue;
                            }

                            let mut all_clusters = path.clone();
                            all_clusters.push(next);

                            debug_assert!(
                                all_clusters.windows(2).all(|w| {
                                    let f0 = graph
                                        .clusters
                                        .iter()
                                        .find(|c| c.id == w[0])
                                        .unwrap()
                                        .frame_span
                                        .0;
                                    let f1 = graph
                                        .clusters
                                        .iter()
                                        .find(|c| c.id == w[1])
                                        .unwrap()
                                        .frame_span
                                        .0;
                                    f0 <= f1
                                }),
                                "I4.13: Multi cluster span ordered by frame_min"
                            );

                            let actor_set = recovered_actor_set(&view_next.actor_set, index.root_eoa());
                            motifs.push(TopologicalMotif::BinaryExchange {
                                span: ClusterSpan::Multi(all_clusters.clone()),
                                actor_set,
                                counterparty: counterparty_in,
                                asset_in: in_.transfer.asset,
                                asset_out: out.transfer.asset,
                                amount_in: in_.transfer.amount,
                                amount_out: out.transfer.amount,
                                transfer_refs: vec![out.ref_, in_.ref_],
                            });
                            debug_assert_ne!(in_.transfer.asset, out.transfer.asset, "I4.5");
                            recovered_clusters.extend(all_clusters.iter().copied());
                            local_recovered = true;
                        } else {
                            had_blocked_match = true;
                        }
                    }
                }

                if depth < MAX_RECOVERY_DEPTH {
                    let mut next_path = path.clone();
                    next_path.push(next);
                    queue.push_back((next, depth + 1, next_path));
                }
            }
        }

        if !local_recovered && had_blocked_match {
            let cluster = graph
                .clusters
                .iter()
                .find(|c| c.id == c_i)
                .expect("cluster");
            let view = &views[&c_i];
            motifs.push(build_ambiguous_flow(cluster, view, index, true));
        }
    }

    strip_ambiguous_superseded(motifs, &recovered_clusters);
}

fn strip_ambiguous_superseded(motifs: &mut Vec<TopologicalMotif>, recovered: &BTreeSet<ClusterId>) {
    use crate::motifs::types::AmbiguityReason;
    motifs.retain(|m| {
        if let TopologicalMotif::AmbiguousFlow { span, reason, .. } = m {
            if let ClusterSpan::Single(cid) = span {
                if recovered.contains(cid) {
                    return matches!(
                        reason,
                        AmbiguityReason::RouterCollapse | AmbiguityReason::CrossClusterFragmentation
                    );
                }
            }
        }
        true
    });
}
