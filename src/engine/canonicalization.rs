//! Canonicalization helpers for deterministic, noise-tolerant inputs.
//!
//! These helpers keep semantic scoring stable when equivalent transfers are
//! presented in different orders or include no-op noise.

use std::collections::HashSet;

use alloy_primitives::Address;

use crate::engine::flow::{compute_flow_state, FlowState};
use crate::engine::primitives::{Primitive, PrimitiveKind, TransferRef};
use crate::engine::reconstruction::{AssetId, Movement};
use crate::engine::transfers::Transfer;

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

fn primitive_kind_rank(kind: PrimitiveKind) -> u8 {
    match kind {
        PrimitiveKind::Mint => 0,
        PrimitiveKind::Burn => 1,
        PrimitiveKind::Exchange => 2,
        PrimitiveKind::RoundTripSameAsset => 3,
        PrimitiveKind::SingleAssetInflow => 4,
        PrimitiveKind::SingleAssetOutflow => 5,
        PrimitiveKind::Unclassified => 6,
    }
}

/// Remove no-op movement noise and stabilize movement ordering.
pub fn canonicalize_movements(mut movements: Vec<Movement>) -> Vec<Movement> {
    movements.retain(|m| !m.amount.is_zero() && m.from != m.to);
    movements.sort_by_cached_key(|m| {
        (
            m.execution_index,
            m.call_depth,
            m.from.0,
            m.to.0,
            asset_sort_key(&m.asset),
            m.amount,
        )
    });
    movements
}

/// Remove no-op transfer noise and stabilize transfer ordering.
pub fn canonicalize_transfers(mut transfers: Vec<Transfer>) -> Vec<Transfer> {
    transfers.retain(|t| !t.amount.is_zero() && t.from != t.to);
    transfers.sort_by_cached_key(|t| {
        (
            t.execution_index,
            t.call_depth,
            t.from.0,
            t.to.0,
            asset_sort_key(&t.asset),
            t.amount,
            t.transfer_id,
        )
    });
    transfers
}

/// Canonicalize primitive internals and output order.
pub fn canonicalize_primitives(
    mut primitives: Vec<Primitive>,
    transfer_count: usize,
) -> Vec<Primitive> {
    for p in &mut primitives {
        let mut refs: Vec<usize> = p
            .transfer_refs
            .iter()
            .map(|r| r.0)
            .filter(|ix| *ix < transfer_count)
            .collect();
        refs.sort_unstable();
        refs.dedup();
        p.transfer_refs = refs.into_iter().map(TransferRef).collect();

        let mut addr_set: HashSet<Address> = p.involved_addresses.iter().copied().collect();
        let mut addrs: Vec<Address> = addr_set.drain().collect();
        addrs.sort_by_key(|a| a.0);
        p.involved_addresses = addrs;

        let mut asset_set: HashSet<AssetId> = p.involved_assets.iter().copied().collect();
        let mut assets: Vec<AssetId> = asset_set.drain().collect();
        assets.sort_by_cached_key(asset_sort_key);
        p.involved_assets = assets;
    }

    primitives.sort_by_cached_key(|p| {
        (
            p.execution_order.unwrap_or(u32::MAX),
            primitive_kind_rank(p.kind),
            p.transfer_refs.first().map_or(usize::MAX, |r| r.0),
        )
    });
    primitives
}

/// Canonical semantic input tuple. Recomputes flow from transfers when available.
pub fn canonicalize_semantic_inputs(
    flow: &FlowState,
    primitives: &[Primitive],
    transfers: &[Transfer],
) -> (FlowState, Vec<Primitive>, Vec<Transfer>) {
    if transfers.is_empty() {
        let canonical_primitives = canonicalize_primitives(primitives.to_vec(), 0);
        return (flow.clone(), canonical_primitives, Vec::new());
    }
    let canonical_transfers = canonicalize_transfers(transfers.to_vec());
    let canonical_flow = compute_flow_state(&canonical_transfers);
    let canonical_primitives =
        canonicalize_primitives(primitives.to_vec(), canonical_transfers.len());
    (canonical_flow, canonical_primitives, canonical_transfers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::hash::movement_id;
    use alloy_primitives::{B256, U256};

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    #[test]
    fn canonicalize_transfers_removes_noop_noise() {
        let h = B256::from([1u8; 32]);
        let token = AssetId::Erc20(addr(0xaa));
        let t = vec![
            Transfer {
                transfer_id: movement_id(&h.0, 2),
                from: addr(1),
                to: addr(2),
                asset: token,
                amount: U256::from(10u64),
                execution_index: 2,
                call_depth: 0,
            },
            Transfer {
                transfer_id: movement_id(&h.0, 1),
                from: addr(3),
                to: addr(3),
                asset: token,
                amount: U256::from(99u64),
                execution_index: 1,
                call_depth: 0,
            },
            Transfer {
                transfer_id: movement_id(&h.0, 0),
                from: addr(2),
                to: addr(1),
                asset: token,
                amount: U256::ZERO,
                execution_index: 0,
                call_depth: 0,
            },
        ];
        let out = canonicalize_transfers(t);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].execution_index, 2);
    }

    #[test]
    fn canonicalize_primitives_dedups_refs() {
        let p = Primitive {
            kind: PrimitiveKind::Exchange,
            involved_addresses: vec![addr(2), addr(1), addr(1)],
            involved_assets: vec![AssetId::Erc20(addr(0xaa)), AssetId::Erc20(addr(0xaa))],
            transfer_refs: vec![TransferRef(4), TransferRef(2), TransferRef(2)],
            execution_order: Some(2),
            involved_external_addresses: vec![],
        };
        let out = canonicalize_primitives(vec![p], 5);
        assert_eq!(out[0].transfer_refs, vec![TransferRef(2), TransferRef(4)]);
        assert_eq!(out[0].involved_addresses, vec![addr(1), addr(2)]);
    }
}
