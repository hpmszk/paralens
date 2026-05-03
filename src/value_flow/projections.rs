use alloy_primitives::{Address, B256};
use tiny_keccak::{Hasher, Keccak};

use crate::reconstruction::movements::encode_asset_wire;
use crate::reconstruction::AssetId;

#[must_use]
pub fn canonical_address(raw: Address, storage_owner: Address) -> Address {
    // §6.1 — Projection 1: economic address follows `storage_owner` when it differs.
    if storage_owner != Address::ZERO && storage_owner != raw {
        storage_owner
    } else {
        raw
    }
}

/// Stable cross-asset id: `keccak256(chain_be || asset_wire(Layout::movement))`.
#[must_use]
pub fn tvfg_asset_id(asset: &AssetId, chain_id: u64) -> B256 {
    let wire = encode_asset_wire(asset);
    let mut payload = Vec::with_capacity(wire.len() + 8);
    payload.extend_from_slice(&chain_id.to_be_bytes());
    payload.extend_from_slice(&wire);
    keccak256(&payload)
}

/// Convenience shim for tooling that only cares about ERC‑20 contract lanes.
#[must_use]
pub fn erc20_asset_id(chain_id: u64, contract: Address) -> B256 {
    tvfg_asset_id(&AssetId::Erc20(contract), chain_id)
}

fn keccak256(bytes: &[u8]) -> B256 {
    let mut k = Keccak::v256();
    let mut out = [0u8; 32];
    k.update(bytes);
    k.finalize(&mut out);
    B256::from(out)
}
