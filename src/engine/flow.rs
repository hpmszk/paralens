//! Layer 3: Flow engine — Transfers → FlowState (gross in/out, net, deterministic hash).

use std::collections::HashMap;

use alloy_primitives::{Address, I256, U256};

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
    pub per_address_asset: HashMap<(Address, AssetId), FlowEntry>,
    pub flow_hash: [u8; 32],
    pub conservation_warnings: Vec<String>,
}

fn asset_key(asset: &AssetId) -> (u8, Vec<u8>) {
    match asset {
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

fn entry_sort_key((addr, asset): &(Address, AssetId)) -> (Vec<u8>, u8, Vec<u8>) {
    (addr.0.to_vec(), asset_key(asset).0, asset_key(asset).1)
}

pub fn compute_flow_state(transfers: &[Transfer]) -> FlowState {
    let mut gross_in: HashMap<(Address, AssetId), U256> = HashMap::new();
    let mut gross_out: HashMap<(Address, AssetId), U256> = HashMap::new();

    for t in transfers {
        *gross_out.entry((t.from, t.asset)).or_insert(U256::ZERO) = gross_out
            .get(&(t.from, t.asset))
            .unwrap_or(&U256::ZERO)
            .saturating_add(t.amount);
        *gross_in.entry((t.to, t.asset)).or_insert(U256::ZERO) = gross_in
            .get(&(t.to, t.asset))
            .unwrap_or(&U256::ZERO)
            .saturating_add(t.amount);
    }

    let mut entries: Vec<((Address, AssetId), FlowEntry)> = gross_in
        .keys()
        .chain(gross_out.keys())
        .copied()
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .map(|k| {
            let gi = gross_in.get(&k).copied().unwrap_or(U256::ZERO);
            let go = gross_out.get(&k).copied().unwrap_or(U256::ZERO);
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

    let mut net_by_asset: HashMap<AssetId, I256> = HashMap::new();
    for ((_, asset), e) in &entries {
        *net_by_asset.entry(*asset).or_insert(I256::ZERO) += e.net;
    }
    let mut conservation_warnings = Vec::new();
    for (asset, sum) in net_by_asset {
        if sum != I256::ZERO {
            conservation_warnings.push(format!("{:?} sum_net != 0: {}", asset, sum));
        }
    }

    let per_address_asset: HashMap<_, _> = entries.into_iter().collect();
    FlowState {
        per_address_asset,
        flow_hash,
        conservation_warnings,
    }
}
