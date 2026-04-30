use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};

use crate::{AssetId, Transfer, enrichment::EnrichedTransfer, execution_graph::cluster::Cluster};

/// Computed once per cluster before any motif detection.
/// All fields are pure structural derivations from trace and transfer data.
/// No field requires prices, protocol knowledge, or external state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorSet {
    /// Address with maximum L1-norm of net-flow vector.
    /// Tie-break: lexicographic ascending (smallest Address bytes wins).
    /// Excludes Address::ZERO (mint/burn endpoint, never an actor).
    /// This is the "counterparty's view of the main participant."
    pub primary: Address,

    /// The address that sent the top-level transaction (tx.from in L1).
    /// Invariant: always an EOA (or contract wallet under EIP-4337).
    /// Sourced from L1 frame data, not from cluster transfers.
    pub root_eoa: Address,

    /// First non-ZERO `from` address in the cluster's trace path
    /// (by ascending frame_index). The address that initiated this cluster.
    /// Under delegatecall, this is the proxy's caller, not the implementation.
    pub initiator: Address,

    /// Address that appears as counterparty in the largest number of
    /// distinct (asset, direction) pairs across this cluster's transfers.
    /// This field identifies routing hubs: high counterparty cardinality
    /// signals an aggregator. Tie-break: lexicographic ascending.
    /// Note: this is NOT the "actor" — it's the address MOST counterparties
    /// interact with. In a direct swap it equals the DEX. In a router it
    /// equals the router itself.
    pub hub: Address,

    /// True iff primary != root_eoa. When true, the cluster was initiated
    /// by an intermediate contract (router, aggregator, relayer).
    /// L5/L6 use this flag to decide whether to project to root_eoa.
    pub is_intermediated: bool,
}

pub fn build_actor_set(
    cluster: &Cluster,
    transfers: &[Transfer],
    root_eoa: Address,
    enriched_transfers: &[EnrichedTransfer],
) -> ActorSet {
    // Resolve the transfer indexes that actually belong to this cluster.
    // We prefer cluster refs; if absent, fall back to enriched refs.
    let mut transfer_indices: Vec<usize> = if cluster.transfer_refs.is_empty() {
        enriched_transfers
            .iter()
            .map(|et| et.transfer_ref.0)
            .collect()
    } else {
        cluster.transfer_refs.iter().map(|r| r.0).collect()
    };
    transfer_indices.retain(|&idx| idx < transfers.len());

    // Step 1: Compute per-(address, asset) incoming/outgoing sums.
    let mut flow_sums: BTreeMap<Address, BTreeMap<AssetId, (U256, U256)>> = BTreeMap::new();
    for idx in transfer_indices.iter().copied() {
        let transfer = &transfers[idx];
        let from = transfer.from;
        let to = transfer.to;
        let asset = transfer.asset;
        let amount = transfer.amount;

        if from != Address::ZERO {
            let entry = flow_sums
                .entry(from)
                .or_default()
                .entry(asset)
                .or_insert((U256::ZERO, U256::ZERO));
            entry.1 += amount; // outgoing
        }
        if to != Address::ZERO {
            let entry = flow_sums
                .entry(to)
                .or_default()
                .entry(asset)
                .or_insert((U256::ZERO, U256::ZERO));
            entry.0 += amount; // incoming
        }
    }

    // L1-norm = Σ |incoming - outgoing| across all assets.
    let l1_norm = |addr: &Address| -> U256 {
        flow_sums
            .get(addr)
            .map(|flows| {
                flows
                    .values()
                    .map(|(incoming, outgoing)| incoming.abs_diff(*outgoing))
                    .sum::<U256>()
            })
            .unwrap_or(U256::ZERO)
    };

    // Step 2: Primary = max L1-norm, tie-break lexicographic ascending.
    let primary = flow_sums
        .keys()
        .filter(|&&a| a != Address::ZERO)
        .max_by(|a, b| l1_norm(a).cmp(&l1_norm(b)).then(b.cmp(a)))  // max norm, min addr
        .copied()
        .unwrap_or(root_eoa);

    // Step 3: Initiator = first non-ZERO `from` by frame_index.
    let initiator = transfer_indices
        .iter()
        .filter_map(|&idx| transfers.get(idx))
        .filter(|t| t.from != Address::ZERO)
        .min_by_key(|t| t.frame_index.unwrap_or(usize::MAX))
        .map(|t| t.from)
        .unwrap_or(root_eoa);

    // Step 4: Hub = address appearing as counterparty most often.
    // Counterparty of address X in transfer t = the other address in t.
    // Count distinct (asset, direction) pairs per address.
    let mut counterparty_score: BTreeMap<Address, usize> = BTreeMap::new();
    for t in transfer_indices
        .iter()
        .filter_map(|&idx| transfers.get(idx))
    {
        if t.from != Address::ZERO && t.to != Address::ZERO {
            *counterparty_score.entry(t.to).or_insert(0) += 1;
            *counterparty_score.entry(t.from).or_insert(0) += 1;
        }
    }
    // Hub maximizes score; tie-break lexicographic ascending.
    let hub = counterparty_score.iter()
        .max_by(|(a_addr, a_score), (b_addr, b_score)|
            a_score.cmp(b_score).then(b_addr.cmp(a_addr)))
        .map(|(addr, _)| *addr)
        .unwrap_or(primary);

    ActorSet {
        is_intermediated: primary != root_eoa,
        primary, root_eoa, initiator, hub,
    }
}