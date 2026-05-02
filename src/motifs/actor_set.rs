use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};

use crate::enrichment::TransferRef;
use crate::execution_graph::cluster::Cluster;

use super::types::{L4TransferView, TransferIndex};
///  Question 1 
///If it is the root node, we can take as the tx.from as the primary
/// if not this problem will happen
/// === Cluster 0 =================================
// Trace: [] | Frame span: [0..1) | Transfers: 1
// Frames:
//   - [0] TOPLEVEL     0xdf1939..e781b8 -> 0x881d40..8d300c value=2400000000000000 gas=201649
// Transfers:
//   - [0] 0xdf1939..e781b8 -> 0x881d40..8d300c | ETH 2400000000000000 | frame=0 caller=0xdf1939..e781b8 owner=0x881d40..8d300c event=none
// Actors:
//   - primary: 0x881d40..8d300c
//   - initiator: 0xdf1939..e781b8
//   - root_eoa: 0xdf1939..e781b8
//   - hub: 0x881d40..8d300c
//   - intermediated: true
// Derived topology:
//   - shape: 1_in:0_out:0_mint:0_burn
//   - counterparties: 0xdf1939..e781b8
// Edges:
//   - -> cluster 1 frame_contains
//   - -> cluster 1 asset_handoff ETH via 0x881d40..8d300c
// Motifs:
//   - LinearTransfer
// Checks:
//   - transfer_presence: ok
 // - ambiguous_flow: no
/// Check the primary is selected wrong here
/// 
/// Question 2 
/// in this one the primary is selected as the root eoa, but the frame initiator is different 
/// Frames:
//   - [4] STATICCALL   0x74de5d..016631 -> 0xc02aaa..756cc2 value=0 gas=2717
//   Transfers:
//     - none
//   Actors:
//     - primary: 0xdf1939..e781b8
//     - initiator: 0xdf1939..e781b8
//     - root_eoa: 0xdf1939..e781b8
//     - hub: 0xdf1939..e781b8
//     - intermediated: false
//   Derived topology:
//     - shape: 0_in:0_out:0_mint:0_burn
//     - counterparties: none
//   Edges:
//     - none
//   Motifs:
//     - AmbiguousFlow
//       why: other (unclassified_topology) | shape=0_in:0_out:0_mint:0_burn | transfers=0 | participants=0 | assets=0
//   Checks:
//     - WARN no transfers in cluster
//     - ambiguous_flow: yes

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

    /// Address that appears most often as an endpoint in transfers between two
    /// non-zero addresses (tie-break: lexicographic ascending).
    /// In a direct swap it often equals the DEX; in a router, the router.
    pub hub: Address,

    /// True iff primary != root_eoa. When true, the cluster was initiated
    /// by an intermediate contract (router, aggregator, relayer).
    /// L5/L6 use this flag to decide whether to project to root_eoa.
    pub is_intermediated: bool,
}

pub fn build_actor_set(cluster: &Cluster, index: &TransferIndex<'_>, root_eoa: Address) -> ActorSet {
    let transfer_refs: Vec<TransferRef> = cluster.transfer_refs.iter().copied().collect();

    let views: Vec<L4TransferView<'_>> = transfer_refs
        .iter()
        .filter_map(|r| index.get(*r))
        .collect();

    debug_assert!(
        cluster.transfer_refs.is_empty() || views.len() == cluster.transfer_refs.len(),
        "L4: every cluster transfer_ref must resolve in TransferIndex"
    );

    // Step 1: net flow per (address, asset) using signed-style balance: in - out.
    let mut flow_sums: BTreeMap<Address, BTreeMap<crate::reconstruction::AssetId, (U256, U256)>> =
        BTreeMap::new();
    for v in &views {
        let t = v.transfer;
        let from = t.from;
        let to = t.to;
        let asset = t.asset;
        let amount = t.amount;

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


    // Step 2: Primary = max L1-norm, tie-break lexicographic ascending (min addr).
    let primary = flow_sums
        .keys()
        .filter(|&&a| a != Address::ZERO)
        .max_by(|a, b| l1_norm(a).cmp(&l1_norm(b)).then(b.cmp(a)))
        .copied()
        .unwrap_or(root_eoa);

    debug_assert_ne!(
        primary,
        Address::ZERO,
        "I4.11: ActorSet.primary must not be ZERO"
    );

    // Step 3: Initiator — earliest transfer by frame_index; use `from` if non-zero else `to`
    // (`docs/motifs.md` §4).
    let initiator = views
        .iter()
        .min_by_key(|v| v.frame_index())
        .map(|v| {
            let t = v.transfer;
            if t.from != Address::ZERO {
                t.from
            } else {
                t.to
            }
        })
        .unwrap_or(root_eoa);

    // Step 4: Hub — count endpoint appearances on transfers with both ends non-zero.
    let mut counterparty_score: BTreeMap<Address, usize> = BTreeMap::new();
    for v in &views {
        let t = v.transfer;
        if t.from != Address::ZERO && t.to != Address::ZERO {
            *counterparty_score.entry(t.to).or_insert(0) += 1;
            *counterparty_score.entry(t.from).or_insert(0) += 1;
        }
    }
    let hub = counterparty_score
        .iter()
        .max_by(|(a_addr, a_score), (b_addr, b_score)| {
            a_score.cmp(b_score).then(b_addr.cmp(a_addr))
        })
        .map(|(addr, _)| *addr)
        .unwrap_or(primary);
    let root_eoa_in_cluster = cluster.transfer_refs.iter().filter_map(|r| index.get(*r)).any(|v| v.transfer.from == root_eoa || v.transfer.to == root_eoa);
    if root_eoa_in_cluster {
        return ActorSet {
            is_intermediated: false,
            primary: initiator,
            root_eoa,
            initiator: root_eoa,
            hub: hub,
        };
    }
    ActorSet {
        is_intermediated: primary != root_eoa,
        primary,
        root_eoa,
        initiator,
        hub,
    }
}

/// True if at least two distinct non-zero addresses share the maximum L1-norm (§6.9 `ActorNormTie`).
/// L1 norm of `addr` in this cluster (for ambiguity / tie detection).
pub fn primary_l1_norm(cluster: &Cluster, index: &TransferIndex<'_>, addr: Address) -> U256 {
    let views: Vec<_> = cluster
        .transfer_refs
        .iter()
        .filter_map(|r| index.get(*r))
        .collect();

    let mut flow_sums: BTreeMap<Address, BTreeMap<crate::reconstruction::AssetId, (U256, U256)>> =
        BTreeMap::new();
    for v in &views {
        let t = v.transfer;
        if t.from != Address::ZERO {
            let e = flow_sums
                .entry(t.from)
                .or_default()
                .entry(t.asset)
                .or_insert((U256::ZERO, U256::ZERO));
            e.1 += t.amount;
        }
        if t.to != Address::ZERO {
            let e = flow_sums
                .entry(t.to)
                .or_default()
                .entry(t.asset)
                .or_insert((U256::ZERO, U256::ZERO));
            e.0 += t.amount;
        }
    }

    flow_sums
        .get(&addr)
        .map(|flows| {
            flows
                .values()
                .map(|(i, o)| i.abs_diff(*o))
                .sum::<U256>()
        })
        .unwrap_or(U256::ZERO)
}

pub fn actor_norm_tie(
    cluster: &Cluster,
    index: &TransferIndex<'_>,
    _primary: Address,
    primary_norm: U256,
) -> bool {
    let views: Vec<_> = cluster
        .transfer_refs
        .iter()
        .filter_map(|r| index.get(*r))
        .collect();

    let mut flow_sums: BTreeMap<Address, BTreeMap<crate::reconstruction::AssetId, (U256, U256)>> =
        BTreeMap::new();
    for v in &views {
        let t = v.transfer;
        if t.from != Address::ZERO {
            let e = flow_sums
                .entry(t.from)
                .or_default()
                .entry(t.asset)
                .or_insert((U256::ZERO, U256::ZERO));
            e.1 += t.amount;
        }
        if t.to != Address::ZERO {
            let e = flow_sums
                .entry(t.to)
                .or_default()
                .entry(t.asset)
                .or_insert((U256::ZERO, U256::ZERO));
            e.0 += t.amount;
        }
    }

    let l1_norm = |addr: &Address| -> U256 {
        flow_sums
            .get(addr)
            .map(|flows| {
                flows
                    .values()
                    .map(|(i, o)| i.abs_diff(*o))
                    .sum::<U256>()
            })
            .unwrap_or(U256::ZERO)
    };

    let mut count_at_max = 0u32;
    for addr in flow_sums.keys() {
        if *addr == Address::ZERO {
            continue;
        }
        if l1_norm(addr) == primary_norm {
            count_at_max += 1;
        }
    }
    count_at_max >= 2 && primary_norm > U256::ZERO
}
