//! Layer 4 — Primitive detection types.
//! Atomic economic signals only; no semantic naming.

use std::collections::HashSet;

use alloy_primitives::Address;

use crate::engine::reconstruction::AssetId;

/// Reference to a transfer in the tx's transfer list (index).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TransferRef(pub usize);

/// Kind of atomic economic primitive.
/// Minimal, mutually-exclusive, transfer-partitioning set of atomic economic invariants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrimitiveKind {
    Mint,
    Burn,
    MultiAssetInflow,
    MultiAssetOutflow,
    SingleAssetInflow,
    SingleAssetOutflow,
    Exchange,
    RoundTripSameAsset,
    /// Optional: transfers that could not be classified into any strict invariant.
    Unclassified,
}

fn asset_sort_key(a: &AssetId) -> (u8, Vec<u8>) {
    match a {
        AssetId::NativeEth => (0, vec![]),
        AssetId::Erc20(addr) => (1, addr.0.to_vec()),
        AssetId::Nft(addr, id) => {
            let mut v = addr.0.to_vec();
            v.extend_from_slice(&id.to_be_bytes::<32>());
            (2, v)
        }
        AssetId::Erc1155(addr, id) => {
            let mut v = addr.0.to_vec();
            v.extend_from_slice(&id.to_be_bytes::<32>());
            (3, v)
        }
    }
}

/// One detected primitive: kind, involved addresses/assets, and contributing transfers.
#[derive(Clone, Debug)]
pub struct Primitive {
    pub kind: PrimitiveKind,
    pub involved_addresses: Vec<Address>,
    pub involved_assets: Vec<AssetId>,
    pub transfer_refs: Vec<TransferRef>,
    /// Minimum execution_index of the primitive's transfers; enables causal ordering (Layer 5).
    pub execution_order: Option<u32>,
    /// When EngineConfig.external_boundary is set: subset of involved_addresses in that set.
    pub involved_external_addresses: Vec<Address>,
}

impl Primitive {
    pub fn new(
        kind: PrimitiveKind,
        involved_addresses: Vec<Address>,
        involved_assets: Vec<AssetId>,
        transfer_refs: Vec<TransferRef>,
    ) -> Self {
        let involved_addresses: Vec<Address> = {
            let set: HashSet<Address> = involved_addresses.into_iter().collect();
            let mut v: Vec<Address> = set.into_iter().collect();
            v.sort_by_key(|a| a.0);
            v
        };
        let involved_assets: Vec<AssetId> = {
            let set: HashSet<AssetId> = involved_assets.into_iter().collect();
            let mut v: Vec<AssetId> = set.into_iter().collect();
            v.sort_by_key(asset_sort_key);
            v
        };
        Self {
            kind,
            involved_addresses,
            involved_assets,
            transfer_refs,
            execution_order: None,
            involved_external_addresses: Vec::new(),
        }
    }
}
