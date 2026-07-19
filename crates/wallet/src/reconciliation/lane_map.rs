//! Recover the `LaneId → AssetId` mapping the rest of the engine throws away.
//!
//! A [`LaneId`] is a one-way keccak hash of `(chain_id, AssetId)`, so you cannot
//! get a token address back out of it. Reconciliation needs that address to call
//! `balanceOf`, so we rebuild the inverse map from a transaction's evidence (the
//! same assets `economic_valuation::unique_assets` enumerates) and accumulate it
//! across a wallet's history.

use std::collections::BTreeMap;

use paralens::l1_evidence::Evidence;
use paralens::l2_ledger::asset_lane_id;
use paralens::l2_ledger::tvfg::LaneId;
use paralens::reconstruction::{AssetId, MovementSource};

/// Build the `LaneId → AssetId` map for one transaction's evidence. Always
/// includes native ETH; adds every log- or trace-backed economic movement asset.
#[must_use]
pub fn lane_asset_map(chain_id: u64, evidence: &Evidence) -> BTreeMap<LaneId, AssetId> {
    let mut map = BTreeMap::new();
    map.insert(
        asset_lane_id(chain_id, &AssetId::NativeEth),
        AssetId::NativeEth,
    );
    for movement in &evidence.movements.economic {
        if matches!(
            movement.movement_source,
            MovementSource::Log | MovementSource::Trace
        ) {
            map.insert(
                asset_lane_id(chain_id, &movement.asset),
                movement.asset.clone(),
            );
        }
    }
    map
}

/// Fold another transaction's lane map into a running, wallet-wide map.
pub fn merge_lane_assets(into: &mut BTreeMap<LaneId, AssetId>, from: BTreeMap<LaneId, AssetId>) {
    into.extend(from);
}
