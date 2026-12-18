//! Content addressing for immutable registry snapshots.

use serde::Serialize;

use crate::registry::types::{
    AssetRelation, BridgeEntry, CodeHashFingerprint, ContractEntry, EntryPointEntry, EventEntry,
    FactoryEntry, RegistrySnapshot, RegistrySnapshotId, SelectorEntry,
};

#[derive(Serialize)]
struct SnapshotHashView<'a> {
    built_at_block: u64,
    contracts: &'a [ContractEntry],
    events: &'a [EventEntry],
    selectors: &'a [SelectorEntry],
    asset_relations: &'a [AssetRelation],
    factories: &'a [FactoryEntry],
    bridges: &'a [BridgeEntry],
    aa_entrypoints: &'a [EntryPointEntry],
    fingerprints: &'a [CodeHashFingerprint],
}

/// Compute the content-addressed snapshot id.
///
/// The snapshot-level `id` is excluded from the canonical representation so
/// the hash is not self-referential. All object keys are serialized through
/// `serde_json::Value`, whose map type is key-sorted when `preserve_order` is
/// not enabled.
#[must_use]
pub fn compute_snapshot_id(snapshot: &RegistrySnapshot) -> RegistrySnapshotId {
    let view = SnapshotHashView {
        built_at_block: snapshot.built_at_block,
        contracts: &snapshot.contracts,
        events: &snapshot.events,
        selectors: &snapshot.selectors,
        asset_relations: &snapshot.asset_relations,
        factories: &snapshot.factories,
        bridges: &snapshot.bridges,
        aa_entrypoints: &snapshot.aa_entrypoints,
        fingerprints: &snapshot.fingerprints,
    };
    let value = serde_json::to_value(&view).expect("registry snapshot serializes to JSON value");
    let bytes =
        serde_json::to_vec(&value).expect("registry snapshot canonical JSON value serializes");
    let hash = blake3::hash(&bytes);
    format!("blake3:{}", hash.to_hex())
}
