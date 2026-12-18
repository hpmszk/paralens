//! YAML loader for immutable registry snapshots.

use std::path::Path;

use anyhow::{bail, Context, Result};

use crate::registry::hash::compute_snapshot_id;
use crate::registry::types::{RegistryEntryId, RegistrySnapshot};

/// Load a registry snapshot from YAML, normalize it, assign entry ids, and
/// compute its content-addressed snapshot id.
pub fn load_registry_from_yaml(path: &Path) -> Result<RegistrySnapshot> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("reading registry YAML at {}", path.display()))?;
    load_registry_from_slice(&bytes, &path.display().to_string())
}

/// Load a registry snapshot from in-memory YAML bytes. Mirrors
/// [`load_registry_from_yaml`] but reads no filesystem — used by binaries (e.g.
/// the HTTP API) that embed the registry with `include_str!` so they run in a
/// stripped runtime image with no source tree on disk.
pub fn load_registry_from_slice(bytes: &[u8], source: &str) -> Result<RegistrySnapshot> {
    let mut snapshot: RegistrySnapshot = serde_yaml::from_slice(bytes)
        .with_context(|| format!("deserializing registry YAML from {source}"))?;
    let loaded_id = (!snapshot.id.is_empty()).then(|| snapshot.id.clone());

    normalize_snapshot_entries(&mut snapshot);
    assign_entry_ids(&mut snapshot);

    let computed_id = compute_snapshot_id(&snapshot);
    if let Some(loaded_id) = loaded_id {
        if loaded_id != computed_id {
            bail!("registry snapshot id mismatch: loaded {loaded_id}, computed {computed_id}");
        }
    }
    snapshot.id = computed_id;
    Ok(snapshot)
}

fn normalize_snapshot_entries(snapshot: &mut RegistrySnapshot) {
    snapshot.id.clear();

    for entry in &mut snapshot.contracts {
        entry.id = 0;
    }
    for entry in &mut snapshot.events {
        entry.id = 0;
        entry.valid_emitter_roles.sort();
        entry.valid_emitter_roles.dedup();
    }
    for entry in &mut snapshot.selectors {
        entry.id = 0;
        entry.valid_target_roles.sort();
        entry.valid_target_roles.dedup();
    }
    for capability in &mut snapshot.capabilities {
        capability.provides.sort();
        capability.provides.dedup();
        capability.callback_selectors.sort();
        capability.callback_selectors.dedup();
        capability.invariant_semantics.sort();
        capability.invariant_semantics.dedup();
    }
    for entry in &mut snapshot.asset_relations {
        entry.id = 0;
        entry.underlying.sort();
        entry.underlying.dedup();
    }
    for entry in &mut snapshot.factories {
        entry.id = 0;
    }
    for entry in &mut snapshot.bridges {
        entry.id = 0;
        entry.local_events.sort();
        entry.local_events.dedup();
        entry.asset_map.sort();
        entry.asset_map.dedup();
    }
    for entry in &mut snapshot.aa_entrypoints {
        entry.id = 0;
    }
    for entry in &mut snapshot.fingerprints {
        entry.id = 0;
    }

    snapshot.contracts.sort();
    snapshot.events.sort();
    snapshot.selectors.sort();
    snapshot.capabilities.sort();
    snapshot.asset_relations.sort();
    snapshot.factories.sort();
    snapshot.bridges.sort();
    snapshot.aa_entrypoints.sort();
    snapshot.fingerprints.sort();
}

fn assign_entry_ids(snapshot: &mut RegistrySnapshot) {
    let mut next_id: RegistryEntryId = 1;

    for entry in &mut snapshot.contracts {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.events {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.selectors {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.asset_relations {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.factories {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.bridges {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.aa_entrypoints {
        entry.id = next_id;
        next_id += 1;
    }
    for entry in &mut snapshot.fingerprints {
        entry.id = next_id;
        next_id += 1;
    }
}
