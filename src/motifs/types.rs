//! L4 motif types and transfer index (`docs/motifs.md` §5–6, §3).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use alloy_primitives::{Address, B256, U256};
use smallvec::SmallVec;

use crate::enrichment::{EnrichedTransfer, TransferRef};
use crate::execution_graph::cluster::ClusterId;
use crate::execution_graph::ExecutionGraph;
use crate::reconstruction::{AssetId, Transfer};

use super::actor_set::ActorSet;

// ---------------------------------------------------------------------------
// L4 transfer projection (unifies `Transfer` + `EnrichedTransfer`)
// ---------------------------------------------------------------------------

/// Per-transfer view for L4. Graph endpoints use token `from` / `to`; mint causal checks use
/// [`EnrichedTransfer::storage_owner`] on the minting log’s enriched row (`docs/motifs.md` §3, §6.3).
#[derive(Clone, Copy, Debug)]
pub struct L4TransferView<'a> {
    pub transfer: &'a Transfer,
    pub enriched: &'a EnrichedTransfer,
    pub ref_: TransferRef,
    pub cluster_id: ClusterId,
    pub mint_flag: bool,
    pub burn_flag: bool,
}

impl<'a> L4TransferView<'a> {
    #[inline]
    pub fn from_storage_owner(self) -> Address {
        self.transfer.from
    }

    #[inline]
    pub fn to_storage_owner(self) -> Address {
        self.transfer.to
    }

    /// Emitting frame storage owner (for `MintAgainstAsset` / `BurnForAsset` causal same-cluster checks).
    #[inline]
    pub fn emitter_storage_owner(self) -> Address {
        self.enriched.storage_owner
    }

    #[inline]
    pub fn frame_index(self) -> usize {
        self.transfer
            .frame_index
            .expect("L4 invariant: attributed transfers have frame_index")
    }
}

// ---------------------------------------------------------------------------
// TransferIndex
// ---------------------------------------------------------------------------

/// Built once at pipeline entry (`docs/motifs.md` §3).
#[derive(Debug, Clone)]
pub struct TransferIndex<'a> {
    pub transfers: &'a [Transfer],
    pub enriched: &'a [EnrichedTransfer],
    pub root_eoa: Address,
    /// `TransferRef` → cluster membership (exactly one cluster each when graph is valid).
    pub ref_cluster: HashMap<TransferRef, ClusterId>,
    pub by_cluster: BTreeMap<ClusterId, Vec<TransferRef>>,
    pub by_address: BTreeMap<Address, Vec<TransferRef>>,
}

impl<'a> TransferIndex<'a> {
    pub fn build(
        graph: &ExecutionGraph,
        transfers: &'a [Transfer],
        enriched: &'a [EnrichedTransfer],
        root_eoa: Address,
    ) -> Self {
        debug_assert_eq!(
            transfers.len(),
            enriched.len(),
            "L4: transfers and enriched must align 1:1"
        );

        let mut ref_cluster: HashMap<TransferRef, ClusterId> = HashMap::new();
        let mut by_cluster: BTreeMap<ClusterId, Vec<TransferRef>> = BTreeMap::new();

        for cluster in &graph.clusters {
            let mut refs: Vec<TransferRef> = cluster.transfer_refs.iter().copied().collect();
            refs.sort();
            for r in &refs {
                ref_cluster.insert(*r, cluster.id);
            }
            by_cluster.insert(cluster.id, refs);
        }

        let mut by_address: BTreeMap<Address, Vec<TransferRef>> = BTreeMap::new();
        for (i, t) in transfers.iter().enumerate() {
            let r = TransferRef(i);
            by_address.entry(t.from).or_default().push(r);
            by_address.entry(t.to).or_default().push(r);
        }
        for refs in by_address.values_mut() {
            refs.sort();
            refs.dedup();
        }

        Self {
            transfers,
            enriched,
            root_eoa,
            ref_cluster,
            by_cluster,
            by_address,
        }
    }

    #[inline]
    pub fn root_eoa(&self) -> Address {
        self.root_eoa
    }

    pub fn get(&self, r: TransferRef) -> Option<L4TransferView<'a>> {
        let idx = r.0;
        let transfer = self.transfers.get(idx)?;
        let enriched = self.enriched.get(idx)?;
        let cluster_id = *self.ref_cluster.get(&r)?;
        let mint_flag = transfer.from == Address::ZERO;
        let burn_flag = transfer.to == Address::ZERO;
        Some(L4TransferView {
            transfer,
            enriched,
            ref_: r,
            cluster_id,
            mint_flag,
            burn_flag,
        })
    }

    pub fn expect_view(&self, r: TransferRef) -> L4TransferView<'a> {
        self.get(r).expect("TransferRef must resolve in TransferIndex")
    }

    pub fn contains(&self, r: TransferRef) -> bool {
        r.0 < self.transfers.len() && self.ref_cluster.contains_key(&r)
    }
}

// ---------------------------------------------------------------------------
// ClusterSpan
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClusterSpan {
    Single(ClusterId),
    Multi(Vec<ClusterId>),
}

impl ClusterSpan {
    pub fn primary_cluster(&self) -> ClusterId {
        match self {
            ClusterSpan::Single(id) => *id,
            ClusterSpan::Multi(ids) => ids[0],
        }
    }

    pub fn all_clusters(&self) -> &[ClusterId] {
        match self {
            ClusterSpan::Single(id) => std::slice::from_ref(id),
            ClusterSpan::Multi(ids) => ids.as_slice(),
        }
    }

    pub fn is_cross_cluster(&self) -> bool {
        matches!(self, ClusterSpan::Multi(_))
    }
}

// ---------------------------------------------------------------------------
// Topology signature & ambiguity
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopologySignature {
    pub hash: B256,
    pub shape_descriptor: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AmbiguityReason {
    MultipleCounterparties,
    OverlappingAssets,
    MintBurnCoexistence,
    StandaloneMintBurn,
    ActorNormTie,
    CrossClusterFragmentation,
    HiddenAccounting,
    ReentrantHookCollision,
    RouterCollapse,
    StructuralGap {
        frame_span_size: usize,
        observed_transfers: usize,
    },
    ExcessiveRoundTripCardinality,
    Other { context: &'static str },
}

// ---------------------------------------------------------------------------
// TopologicalMotif
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopologicalMotif {
    BinaryExchange {
        span: ClusterSpan,
        actor_set: ActorSet,
        counterparty: Address,
        asset_in: AssetId,
        asset_out: AssetId,
        amount_in: U256,
        amount_out: U256,
        transfer_refs: Vec<TransferRef>,
    },
    MultiAssetExchange {
        span: ClusterSpan,
        actor_set: ActorSet,
        counterparty: Address,
        inflows: Vec<(AssetId, U256)>,
        outflows: Vec<(AssetId, U256)>,
        transfer_refs: Vec<TransferRef>,
    },
    MintAgainstAsset {
        span: ClusterSpan,
        actor_set: ActorSet,
        counterparty: Address,
        asset_consumed: AssetId,
        asset_minted: AssetId,
        amount_consumed: U256,
        amount_minted: U256,
        mint_causal_distance: u8,
        transfer_refs: Vec<TransferRef>,
    },
    BurnForAsset {
        span: ClusterSpan,
        actor_set: ActorSet,
        counterparty: Address,
        asset_burned: AssetId,
        asset_received: AssetId,
        amount_burned: U256,
        amount_received: U256,
        burn_causal_distance: u8,
        transfer_refs: Vec<TransferRef>,
    },
    ThirdPartyBurnRedemption {
        span: ClusterSpan,
        actor_set: ActorSet,
        victim: Address,
        counterparty: Address,
        asset_burned: AssetId,
        asset_redeemed: AssetId,
        amount_burned: U256,
        amount_redeemed: U256,
        burn_initiated_by_actor: bool,
        transfer_refs: Vec<TransferRef>,
    },
    RoundTrip {
        span: ClusterSpan,
        actor_set: ActorSet,
        counterparty: Address,
        asset: AssetId,
        amount_received: U256,
        amount_returned: U256,
        delta: alloy_primitives::I256,
        interior_cluster_count: usize,
        transfer_refs: Vec<TransferRef>,
    },
    LinearTransfer {
        span: ClusterSpan,
        actor_set: ActorSet,
        from: Address,
        to: Address,
        asset: AssetId,
        amount: U256,
        transfer_refs: Vec<TransferRef>,
    },
    PassThrough {
        span: ClusterSpan,
        actor_set: ActorSet,
        via: Address,
        destination: Address,
        asset: AssetId,
        amount_in: U256,
        amount_out: U256,
        transfer_refs: Vec<TransferRef>,
    },
    AmbiguousFlow {
        span: ClusterSpan,
        actor_set: ActorSet,
        signature: TopologySignature,
        reason: AmbiguityReason,
        participating_addresses: BTreeSet<Address>,
        asset_set: BTreeSet<AssetId>,
        transfer_count: usize,
    },
}

impl TopologicalMotif {
    pub fn span(&self) -> ClusterSpan {
        match self {
            TopologicalMotif::BinaryExchange { span, .. }
            | TopologicalMotif::MultiAssetExchange { span, .. }
            | TopologicalMotif::MintAgainstAsset { span, .. }
            | TopologicalMotif::BurnForAsset { span, .. }
            | TopologicalMotif::ThirdPartyBurnRedemption { span, .. }
            | TopologicalMotif::RoundTrip { span, .. }
            | TopologicalMotif::LinearTransfer { span, .. }
            | TopologicalMotif::PassThrough { span, .. }
            | TopologicalMotif::AmbiguousFlow { span, .. } => span.clone(),
        }
    }

    pub fn discriminant(&self) -> u8 {
        match self {
            TopologicalMotif::AmbiguousFlow { .. } => 0,
            TopologicalMotif::BinaryExchange { .. } => 1,
            TopologicalMotif::BurnForAsset { .. } => 2,
            TopologicalMotif::LinearTransfer { .. } => 3,
            TopologicalMotif::MintAgainstAsset { .. } => 4,
            TopologicalMotif::MultiAssetExchange { .. } => 5,
            TopologicalMotif::PassThrough { .. } => 6,
            TopologicalMotif::RoundTrip { .. } => 7,
            TopologicalMotif::ThirdPartyBurnRedemption { .. } => 8,
        }
    }

    pub fn transfer_refs(&self) -> &[TransferRef] {
        match self {
            TopologicalMotif::BinaryExchange { transfer_refs, .. }
            | TopologicalMotif::MultiAssetExchange { transfer_refs, .. }
            | TopologicalMotif::MintAgainstAsset { transfer_refs, .. }
            | TopologicalMotif::BurnForAsset { transfer_refs, .. }
            | TopologicalMotif::ThirdPartyBurnRedemption { transfer_refs, .. }
            | TopologicalMotif::RoundTrip { transfer_refs, .. }
            | TopologicalMotif::LinearTransfer { transfer_refs, .. }
            | TopologicalMotif::PassThrough { transfer_refs, .. } => transfer_refs.as_slice(),
            TopologicalMotif::AmbiguousFlow { .. } => &[],
        }
    }

    pub fn actor_set(&self) -> &ActorSet {
        match self {
            TopologicalMotif::BinaryExchange { actor_set, .. }
            | TopologicalMotif::MultiAssetExchange { actor_set, .. }
            | TopologicalMotif::MintAgainstAsset { actor_set, .. }
            | TopologicalMotif::BurnForAsset { actor_set, .. }
            | TopologicalMotif::ThirdPartyBurnRedemption { actor_set, .. }
            | TopologicalMotif::RoundTrip { actor_set, .. }
            | TopologicalMotif::LinearTransfer { actor_set, .. }
            | TopologicalMotif::PassThrough { actor_set, .. }
            | TopologicalMotif::AmbiguousFlow { actor_set, .. } => actor_set,
        }
    }
}

// ---------------------------------------------------------------------------
// ClusterView (§7.1)
// ---------------------------------------------------------------------------

pub struct ClusterView<'a> {
    pub cluster_id: ClusterId,
    pub frame_span: (usize, usize),
    pub trace_path_prefix: crate::execution_graph::cluster::TracePath,
    pub from_primary: SmallVec<[L4TransferView<'a>; 4]>,
    pub to_primary: SmallVec<[L4TransferView<'a>; 4]>,
    /// When `primary != execution_hub`, transfers touching [`ActorSet::execution_hub`] only
    /// (used for `BinaryExchange` / `MultiAssetExchange` / `PassThrough` / L4.5).
    pub from_execution_hub: SmallVec<[L4TransferView<'a>; 4]>,
    pub to_execution_hub: SmallVec<[L4TransferView<'a>; 4]>,
    pub mints: SmallVec<[L4TransferView<'a>; 2]>,
    pub burns: SmallVec<[L4TransferView<'a>; 2]>,
    pub other: SmallVec<[L4TransferView<'a>; 8]>,
    pub counterparties: BTreeSet<Address>,
    pub asset_in: BTreeMap<AssetId, U256>,
    pub asset_out: BTreeMap<AssetId, U256>,
    pub actor_set: ActorSet,
    pub participating_addresses: BTreeSet<Address>,
}

impl<'a> ClusterView<'a> {
    pub fn all_transfer_views(&self) -> impl Iterator<Item = L4TransferView<'a>> + '_ {
        self.from_primary
            .iter()
            .chain(self.to_primary.iter())
            .chain(self.other.iter())
            .copied()
    }

    pub fn transfer_count(&self) -> usize {
        self.from_primary.len() + self.to_primary.len() + self.other.len()
    }

    /// Focal address and legs for **exchange-family** motifs and cross-cluster recovery.
    /// Uses execution-hub projection when it differs from economic `primary` (EOA-in-cluster case).
    pub fn exchange_focal_transfers(
        &self,
    ) -> (
        &SmallVec<[L4TransferView<'a>; 4]>,
        &SmallVec<[L4TransferView<'a>; 4]>,
        Address,
    ) {
        if !self.from_execution_hub.is_empty() || !self.to_execution_hub.is_empty() {
            (
                &self.from_execution_hub,
                &self.to_execution_hub,
                self.actor_set.execution_hub,
            )
        } else {
            (
                &self.from_primary,
                &self.to_primary,
                self.actor_set.primary,
            )
        }
    }
}

/// Stable encoding for topology hash (`docs/motifs.md` §6.9).
pub fn asset_canonical_bytes(asset: &AssetId) -> Vec<u8> {
    match asset {
        AssetId::NativeEth => vec![0u8],
        AssetId::Erc20(a) => {
            let mut v = vec![1u8];
            v.extend_from_slice(a.as_slice());
            v
        }
        AssetId::Nft(a, id) => {
            let mut v = vec![2u8];
            v.extend_from_slice(a.as_slice());
            v.extend_from_slice(&id.to_be_bytes::<32>());
            v
        }
        AssetId::Erc1155(a, id) => {
            let mut v = vec![3u8];
            v.extend_from_slice(a.as_slice());
            v.extend_from_slice(&id.to_be_bytes::<32>());
            v
        }
    }
}

pub fn keccak256_bytes(input: &[u8]) -> B256 {
    use tiny_keccak::{Hasher, Keccak};
    let mut k = Keccak::v256();
    let mut out = [0u8; 32];
    k.update(input);
    k.finalize(&mut out);
    B256::from(out)
}
