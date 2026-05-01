//! Single-cluster detectors (`docs/motifs.md` §7.3).

mod ambiguous;
mod binary_exchange;
mod burn;
mod linear;
mod mint;
mod multi_asset;
mod pass_through;
mod third_party_burn;

pub use ambiguous::{build_ambiguous_flow, build_router_collapse_ambiguous};
pub use binary_exchange::try_binary_exchange;
pub use burn::try_burn_for_asset;
pub use linear::try_linear_transfer;
pub use mint::try_mint_against_asset;
pub use multi_asset::try_multi_asset_exchange;
pub use pass_through::try_pass_through_all;
pub use third_party_burn::try_third_party_burn_redemption;

use std::collections::BTreeMap;

use crate::execution_graph::cluster::{Cluster, ClusterId};

use crate::motifs::causal::CausalAdjacency;
use crate::motifs::types::{ClusterView, TopologicalMotif, TransferIndex};

pub fn detect_single_cluster(
    cluster: &Cluster,
    view: &ClusterView<'_>,
    views: &BTreeMap<ClusterId, ClusterView<'_>>,
    index: &TransferIndex<'_>,
    adj: &CausalAdjacency,
) -> Vec<TopologicalMotif> {
    let mut motifs: Vec<TopologicalMotif> = Vec::new();

    if let Some(m) = try_third_party_burn_redemption(view) {
        motifs.push(m);
    }

    if let Some(m) = try_mint_against_asset(view, views, index, adj) {
        motifs.push(m);
    }

    let burn_consumed = motifs
        .iter()
        .any(|m| matches!(m, TopologicalMotif::ThirdPartyBurnRedemption { .. }));

    if !burn_consumed {
        if let Some(m) = try_burn_for_asset(view, views, index, adj) {
            motifs.push(m);
        }
    }

    if motifs.is_empty() {
        if let Some(m) = try_binary_exchange(view) {
            motifs.push(m);
        }
    }

    if motifs.is_empty() {
        if let Some(m) = try_multi_asset_exchange(view) {
            motifs.push(m);
        }
    }

    motifs.extend(try_pass_through_all(view));

    if motifs.is_empty() && (view.from_primary.len() + view.to_primary.len() == 1) {
        if let Some(m) = try_linear_transfer(view) {
            motifs.push(m);
        }
    }

    if motifs.is_empty() {
        motifs.push(build_ambiguous_flow(cluster, view, index, false));
    } else if view.counterparties.len() > 4 {
        motifs.push(build_router_collapse_ambiguous(cluster, view, index));
    }

    debug_assert!(
        !motifs.is_empty(),
        "I4.3: every cluster must yield at least one motif"
    );

    motifs
}
