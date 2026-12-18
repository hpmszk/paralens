//! Content addressing and canonical serialization.
//!
//! Every number a product emits must be re-derivable from archived inputs, so
//! every input gets a content id and every output gets a hash over its canonical
//! form. The scheme mirrors `paralens::registry`'s snapshot id: serialize
//! through `serde_json::Value` (whose map type is key-sorted when
//! `preserve_order` is off), then blake3, then prefix with the algorithm so it
//! can be migrated later.
//!
//! Moved here unchanged from `paralens-incentives`: every content id already
//! sealed into a stored run depends on these exact bytes.

use serde::Serialize;

/// A content-addressed id, rendered as `blake3:<64 hex>`.
///
/// Ordered and hashable so it can key a `BTreeMap` and live in a `BTreeSet`
/// inside [`crate::trust::Lineage`] without perturbing determinism.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct ContentId(String);

impl ContentId {
    /// Wrap an already-formatted id. Round-trips ids read back from storage.
    #[must_use]
    pub fn from_raw(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ContentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Canonical JSON bytes for `value`.
///
/// Going through `serde_json::Value` is the canonicalization step: its map type
/// is a `BTreeMap`, so object keys come out sorted regardless of struct field
/// declaration order. Serializing the value directly would preserve declaration
/// order instead, and two structurally equal artifacts would hash differently.
///
/// # Errors
/// Returns [`CanonicalError`] when `value` cannot be represented as JSON (for
/// example a map with non-string keys, or a float that is NaN).
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>, CanonicalError> {
    let as_value = serde_json::to_value(value).map_err(|e| CanonicalError(e.to_string()))?;
    serde_json::to_vec(&as_value).map_err(|e| CanonicalError(e.to_string()))
}

/// Content id over `value`'s canonical JSON.
///
/// # Errors
/// Propagates [`canonical_json`]'s failure.
pub fn content_id<T: Serialize>(value: &T) -> Result<ContentId, CanonicalError> {
    let bytes = canonical_json(value)?;
    Ok(ContentId(format!(
        "blake3:{}",
        blake3::hash(&bytes).to_hex()
    )))
}

/// Content id over opaque bytes — used for archived HTTP response bodies, where
/// the payload is stored verbatim rather than re-serialized.
#[must_use]
pub fn content_id_bytes(bytes: &[u8]) -> ContentId {
    ContentId(format!("blake3:{}", blake3::hash(bytes).to_hex()))
}

/// A short, domain-separated cache key over `parts`.
///
/// The `b"|"` separator is what stops `("ab", "c")` and `("a", "bc")` from
/// colliding; callers must pass a sentinel rather than omitting an absent
/// component, for the same reason.
#[must_use]
pub fn key_id(parts: &[&[u8]]) -> String {
    let mut hasher = blake3::Hasher::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            hasher.update(b"|");
        }
        hasher.update(part);
    }
    hasher.finalize().to_hex()[..32].to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("canonical serialization failed: {0}")]
pub struct CanonicalError(String);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(serde::Serialize)]
    struct A {
        z: u8,
        a: u8,
    }
    #[derive(serde::Serialize)]
    struct B {
        a: u8,
        z: u8,
    }

    #[test]
    fn canonical_json_is_field_order_independent() {
        // The whole determinism story rests on this: two structs that differ
        // only in declaration order must hash identically.
        let left = canonical_json(&A { z: 2, a: 1 }).expect("canonical");
        let right = canonical_json(&B { a: 1, z: 2 }).expect("canonical");
        assert_eq!(left, right);
        assert_eq!(content_id(&A { z: 2, a: 1 }), content_id(&B { a: 1, z: 2 }));
    }

    #[test]
    fn content_id_is_stable_and_prefixed() {
        let id = content_id(&BTreeMap::from([("k", 1u8)])).expect("id");
        assert!(id.as_str().starts_with("blake3:"), "got {id}");
        assert_eq!(id, content_id(&BTreeMap::from([("k", 1u8)])).expect("id"));
    }

    #[test]
    fn content_id_distinguishes_different_values() {
        let one = content_id(&BTreeMap::from([("k", 1u8)])).expect("id");
        let two = content_id(&BTreeMap::from([("k", 2u8)])).expect("id");
        assert_ne!(one, two);
    }

    #[test]
    fn key_id_separator_prevents_concatenation_collisions() {
        assert_ne!(key_id(&[b"ab", b"c"]), key_id(&[b"a", b"bc"]));
    }
}
