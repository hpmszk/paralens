//! Canonical sort (`docs/motifs.md` §7.6).

use crate::motifs::types::TopologicalMotif;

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
    motifs
}
