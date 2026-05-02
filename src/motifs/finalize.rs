//! Canonical sort (`docs/motifs.md` §7.6).

use std::collections::{BTreeMap, BTreeSet};

use crate::enrichment::TransferRef;
use crate::execution_graph::cluster::ClusterId;
use crate::motifs::types::{ClusterSpan, TopologicalMotif};

fn motif_claim_strength(m: &TopologicalMotif) -> u8 {
    match m {
        TopologicalMotif::ThirdPartyBurnRedemption { .. } => 8,
        TopologicalMotif::MintAgainstAsset { .. } => 7,
        TopologicalMotif::BurnForAsset { .. } => 6,
        TopologicalMotif::BinaryExchange { .. } => 5,
        TopologicalMotif::MultiAssetExchange { .. } => 5,
        TopologicalMotif::RoundTrip { .. } => 4,
        TopologicalMotif::LinearTransfer { .. } => 3,
        TopologicalMotif::PassThrough { .. } => 0,
        TopologicalMotif::AmbiguousFlow { .. } => 0,
    }
}

/// Map each cluster to transfer refs claimed by stronger motifs (for PassThrough dedup).
fn build_cluster_claimed_refs(motifs: &[TopologicalMotif]) -> BTreeMap<ClusterId, BTreeSet<TransferRef>> {
    let mut map: BTreeMap<ClusterId, BTreeSet<TransferRef>> = BTreeMap::new();
    for m in motifs {
        if matches!(m, TopologicalMotif::PassThrough { .. }) {
            continue;
        }
        if motif_claim_strength(m) == 0 {
            continue;
        }
        let refs = m.transfer_refs();
        if refs.is_empty() {
            continue;
        }
        match m.span() {
            ClusterSpan::Single(c) => {
                for r in refs {
                    map.entry(c).or_default().insert(*r);
                }
            }
            ClusterSpan::Multi(ids) => {
                if ids.len() == 2 && refs.len() == 2 {
                    map.entry(ids[0]).or_default().insert(refs[0]);
                    map.entry(ids[1]).or_default().insert(refs[1]);
                } else if ids.len() >= 2 && refs.len() == 2 {
                    map.entry(ids[0]).or_default().insert(refs[0]);
                    map.entry(*ids.last().expect("non-empty")).or_default().insert(refs[1]);
                } else {
                    for c in ids.iter().copied() {
                        for r in refs {
                            map.entry(c).or_default().insert(*r);
                        }
                    }
                }
            }
        }
    }
    map
}

pub fn finalize_motifs(mut motifs: Vec<TopologicalMotif>) -> Vec<TopologicalMotif> {
    motifs.sort_by(|a, b| {
        a.span()
            .primary_cluster()
            .cmp(&b.span().primary_cluster())
            .then(a.discriminant().cmp(&b.discriminant()))
            .then_with(|| match (a.transfer_refs().first(), b.transfer_refs().first()) {
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (Some(_), None) => std::cmp::Ordering::Greater,
                (Some(ra), Some(rb)) => ra.cmp(rb),
            })
    });

    let claimed = build_cluster_claimed_refs(&motifs);
    motifs.retain(|m| {
        if let TopologicalMotif::PassThrough {
            span,
            transfer_refs,
            ..
        } = m
        {
            if transfer_refs.is_empty() {
                return true;
            }
            let cid = span.primary_cluster();
            if let Some(set) = claimed.get(&cid) {
                if transfer_refs.iter().all(|r| set.contains(r)) {
                    return false;
                }
            }
        }
        true
    });

    motifs
}
