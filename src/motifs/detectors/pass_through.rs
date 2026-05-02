//! `PassThrough` (`docs/motifs.md` §6.8).

use alloy_primitives::Address;

use crate::motifs::types::ClusterView;
use crate::motifs::types::{ClusterSpan, TopologicalMotif};

pub fn try_pass_through_all(view: &ClusterView<'_>) -> Vec<TopologicalMotif> {
    let (from_a, _to_a, primary) = view.exchange_focal_transfers();
    let mut out = Vec::new();

    for t_in in from_a.iter() {
        if t_in.mint_flag || t_in.burn_flag {
            continue;
        }
        let via = t_in.to_storage_owner();
        if via == Address::ZERO || via == primary {
            continue;
        }

        let chain = from_a.iter().chain(view.other.iter());
        for t_out in chain {
            if t_out.mint_flag || t_out.burn_flag {
                continue;
            }
            if t_out.from_storage_owner() != via {
                continue;
            }
            let dest = t_out.to_storage_owner();
            if dest == Address::ZERO || dest == primary {
                continue;
            }
            if t_in.transfer.asset != t_out.transfer.asset {
                continue;
            }
            if t_out.transfer.amount > t_in.transfer.amount {
                continue;
            }

            out.push(TopologicalMotif::PassThrough {
                span: ClusterSpan::Single(view.cluster_id),
                actor_set: view.actor_set.clone(),
                via,
                destination: dest,
                asset: t_in.transfer.asset,
                amount_in: t_in.transfer.amount,
                amount_out: t_out.transfer.amount,
                transfer_refs: vec![t_in.ref_, t_out.ref_],
            });
        }
    }

    out
}
