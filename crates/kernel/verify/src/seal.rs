//! Sealing: an artifact's identity is a hash over an explicit view of it.
//!
//! An artifact names the fields that participate in its identity by returning
//! a borrowing *hash view*. Enumerating them, rather than hashing the whole
//! struct, makes adding a field a deliberate decision about whether it changes
//! what the artifact is: execution metadata (wall time, write time) stays out,
//! so a replay of the same inputs seals to the same hash however long it ran.
//!
//! Verification re-hashes the view and compares it with the recorded hash. It
//! is the check a third party runs: it needs the artifact and nothing else.

use serde::Serialize;

use crate::determinism::{content_id, CanonicalError};

/// An artifact whose identity is the content id of its hash view.
pub trait Sealed {
    /// The fields that make up the artifact's identity, borrowed.
    type HashView<'a>: Serialize
    where
        Self: 'a;

    /// The artifact's identity-bearing fields.
    fn hash_view(&self) -> Self::HashView<'_>;

    /// The hash recorded when the artifact was sealed.
    fn output_hash(&self) -> &str;

    /// Whether the artifact matches a hash view it was legitimately sealed
    /// under in an earlier layout.
    ///
    /// Override only for a layout change that is provably content-preserving
    /// for the artifacts it admits (for example, a section that did not exist
    /// yet and is still absent). The default admits nothing.
    ///
    /// # Errors
    /// Returns [`CanonicalError`] when canonicalization fails.
    fn matches_legacy_seal(&self) -> Result<bool, CanonicalError> {
        Ok(false)
    }

    /// The hash the artifact would be sealed with today.
    ///
    /// # Errors
    /// Returns [`CanonicalError`] when canonicalization fails.
    fn recompute_hash(&self) -> Result<String, CanonicalError> {
        Ok(content_id(&self.hash_view())?.to_string())
    }

    /// Recompute the hash and compare it against the sealed one.
    ///
    /// # Errors
    /// Returns [`CanonicalError`] when canonicalization fails.
    fn verify_hash(&self) -> Result<bool, CanonicalError> {
        if self.recompute_hash()? == self.output_hash() {
            return Ok(true);
        }
        self.matches_legacy_seal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Note {
        body: String,
        wall_seconds: u64,
        output_hash: String,
    }

    #[derive(Serialize)]
    struct NoteView<'a> {
        body: &'a str,
    }

    impl Sealed for Note {
        type HashView<'a> = NoteView<'a>;

        fn hash_view(&self) -> NoteView<'_> {
            NoteView { body: &self.body }
        }

        fn output_hash(&self) -> &str {
            &self.output_hash
        }
    }

    fn sealed(body: &str, wall_seconds: u64) -> Note {
        let mut note = Note {
            body: body.into(),
            wall_seconds,
            output_hash: String::new(),
        };
        note.output_hash = note.recompute_hash().expect("hash");
        note
    }

    #[test]
    fn execution_metadata_does_not_change_identity() {
        let fast = sealed("x", 1);
        let slow = sealed("x", 900);
        assert_ne!(fast.wall_seconds, slow.wall_seconds);
        assert_eq!(fast.output_hash, slow.output_hash);
    }

    #[test]
    fn tampering_is_detected() {
        let mut note = sealed("x", 1);
        assert!(note.verify_hash().expect("verify"));
        note.body = "y".into();
        assert!(!note.verify_hash().expect("verify"));
    }
}
