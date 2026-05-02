//! Cross-cluster `BinaryExchange` recovery (`docs/motifs.md` §7.4).

use std::collections::{BTreeSet, VecDeque};

use crate::execution_graph::cluster::ClusterId;
use crate::execution_graph::ExecutionGraph;

use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif, TransferIndex};
use crate::motifs::detectors::build_ambiguous_flow;

const MAX_RECOVERY_DEPTH: usize = 5;

pub fn run_l4_5_recovery(
    motifs: &mut Vec<TopologicalMotif>,
    graph: &ExecutionGraph,
    views: &std::collections::BTreeMap<ClusterId, ClusterView<'_>>,
    causal_adj: &CausalAdjacency,
    index: &TransferIndex<'_>,
) {
    let mut recovered_clusters: BTreeSet<ClusterId> = BTreeSet::new();

    let outflow_only: Vec<ClusterId> = views
        .iter()
        .filter(|(_, v)| {
            v.from_primary.len() == 1 && v.to_primary.is_empty() && v.mints.is_empty()
        })
        .map(|(id, _)| *id)
        .collect();

    for c_i in outflow_only {
        let Some(view_i) = views.get(&c_i) else {
            continue;
        };
        let out = view_i.from_primary[0];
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

            for &child in causal_adj.frame_contains_children(current) {
                let Some(view_child) = views.get(&child) else {
                    continue;
                };

                if view_child.to_primary.len() == 1 {
                    let in_ = view_child.to_primary[0];
                    let counterparty_in = in_.from_storage_owner();
                    if in_.transfer.asset != asset_out
                        && counterparty_in == counterparty_out
                        && !in_.mint_flag
                        && !in_.burn_flag
                    {
                        let intermediates_clean = path[1..].iter().all(|&mid| {
                            if mid == child { return false; }
                            views.get(&mid).map(|v| {
                                // Allow intermediate clusters that have no *economic* transfers
                                // (zero non-mint, non-burn transfers involving non-zero addresses)
                                let economic_transfers = v.from_primary.iter().chain(v.to_primary.iter())
                                    .filter(|t| !t.mint_flag && !t.burn_flag)
                                    .count();
                                economic_transfers == 0
                            }).unwrap_or(false)
                        });

                        if !intermediates_clean {
                            had_blocked_match = true;
                        } else if depth + 1 <= MAX_RECOVERY_DEPTH {
                            let mut all_clusters = path.clone();
                            all_clusters.push(child);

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

                            motifs.push(TopologicalMotif::BinaryExchange {
                                span: ClusterSpan::Multi(all_clusters.clone()),
                                actor_set: view_i.actor_set.clone(),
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
                    next_path.push(child);
                    queue.push_back((child, depth + 1, next_path));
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
    motifs.retain(|m| {
        if let TopologicalMotif::AmbiguousFlow { span, reason, .. } = m {
            if let ClusterSpan::Single(cid) = span {
                if recovered.contains(cid) {
                    return matches!(reason, crate::motifs::types::AmbiguityReason::RouterCollapse);
                }
            }
        }
        true
    });
}
