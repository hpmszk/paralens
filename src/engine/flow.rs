//! Layer 3: Flow engine — Transfers → FlowState (gross in/out, net, deterministic hash).

use ahash::AHashMap;
use alloy_primitives::{Address, I256, U256};

use crate::engine::asset_sort::AssetSortKey;
use crate::engine::hash;
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;

#[derive(Clone, Debug)]
pub struct FlowEntry {
    pub gross_in: U256,
    pub gross_out: U256,
    pub net: I256,
}

#[derive(Clone, Debug)]
pub struct FlowState {
    pub per_address_asset: AHashMap<(Address, AssetId), FlowEntry>,
    pub flow_hash: [u8; 32],
    pub conservation_warnings: Vec<String>,
}

#[derive(Default)]
struct GrossAcc {
    gross_in: U256,
    gross_out: U256,
}

fn entry_sort_key((addr, asset): &(Address, AssetId)) -> (Address, AssetSortKey) {
    (*addr, AssetSortKey::from_asset(asset))
}

pub fn compute_flow_state(transfers: &[Transfer]) -> FlowState {
    let cap = transfers.len().saturating_mul(2).max(8);
    let mut merged: AHashMap<(Address, AssetId), GrossAcc> = AHashMap::with_capacity(cap);
    for t in transfers {
        {
            let e = merged.entry((t.from, t.asset)).or_default();
            e.gross_out = e.gross_out.saturating_add(t.amount);
        }
        {
            let e = merged.entry((t.to, t.asset)).or_default();
            e.gross_in = e.gross_in.saturating_add(t.amount);
        }
    }

    let mut entries: Vec<((Address, AssetId), FlowEntry)> = merged
        .into_iter()
        .map(|(k, acc)| {
            let gi = acc.gross_in;
            let go = acc.gross_out;
            let net = I256::from_raw(gi).saturating_sub(I256::from_raw(go));
            (
                k,
                FlowEntry {
                    gross_in: gi,
                    gross_out: go,
                    net,
                },
            )
        })
        .collect();
    entries.sort_by_cached_key(|(k, _)| entry_sort_key(k));

    let mut canonical = Vec::new();
    for ((addr, asset), e) in &entries {
        canonical.extend_from_slice(addr.as_slice());
        match asset {
            AssetId::NativeEth => canonical.push(0),
            AssetId::Erc20(c) => {
                canonical.push(1);
                canonical.extend_from_slice(c.as_slice());
            }
            AssetId::Nft(c, id) => {
                canonical.push(2);
                canonical.extend_from_slice(c.as_slice());
                canonical.extend_from_slice(&id.to_be_bytes::<32>());
            }
            AssetId::Erc1155(c, id) => {
                canonical.push(3);
                canonical.extend_from_slice(c.as_slice());
                canonical.extend_from_slice(&id.to_be_bytes::<32>());
            }
        }
        canonical.extend_from_slice(&e.gross_in.to_be_bytes::<32>());
        canonical.extend_from_slice(&e.gross_out.to_be_bytes::<32>());
        canonical.extend_from_slice(&e.net.to_be_bytes::<32>());
    }
    let flow_hash = hash::keccak256(&canonical);

    let mut net_by_asset: AHashMap<AssetId, I256> = AHashMap::with_capacity(entries.len());
    for ((_, asset), e) in &entries {
        *net_by_asset.entry(*asset).or_insert(I256::ZERO) += e.net;
    }
    let mut conservation_warnings = Vec::new();
    for (asset, sum) in net_by_asset {
        if sum != I256::ZERO {
            conservation_warnings.push(format!("{:?} sum_net != 0: {}", asset, sum));
        }
    }

    let per_address_asset: AHashMap<_, _> = entries.into_iter().collect();
    FlowState {
        per_address_asset,
        flow_hash,
        conservation_warnings,
    }
}
