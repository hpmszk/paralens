//! Append-only archive of raw Merkl responses.
//!
//! Every fetched body is stored verbatim under its content id, so a run can be
//! replayed from exactly the bytes it saw. Nothing is ever overwritten: Merkl
//! republishes rewards as roots advance, and a run that pinned yesterday's
//! snapshot must keep resolving to yesterday's bytes.

use std::path::Path;

use paralens_txn::datastore::BlobStore;

use crate::determinism::{content_id_bytes, ContentId};

/// Key prefix for archived bodies. Segmented so a blob listing stays legible
/// next to the engine's own L0 caches.
const PREFIX: &str = "incentives/merkl";

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("archive io for {key}: {source}")]
    Io {
        key: String,
        #[source]
        source: std::io::Error,
    },
    #[error("snapshot {0} not found in archive")]
    NotFound(ContentId),
}

/// Content-addressed store for Merkl response bodies.
#[derive(Debug, Clone)]
pub struct Archive {
    blob: BlobStore,
}

impl Archive {
    #[must_use]
    pub fn new(blob: BlobStore) -> Self {
        Self { blob }
    }

    /// Open an archive rooted at `root`, honouring `PARALENS_STORAGE_BACKEND`
    /// so local, S3, R2 and Supabase all work without a code change.
    ///
    /// # Errors
    /// Returns the underlying io error when the backend cannot be opened.
    pub fn open(root: impl AsRef<Path>) -> std::io::Result<Self> {
        Ok(Self::new(BlobStore::from_env(root)?))
    }

    fn key(id: &ContentId) -> String {
        format!("{PREFIX}/{}.json", id.as_str().replace(':', "_"))
    }

    /// Archive `bytes` and return its content id.
    ///
    /// Idempotent: the same body always yields the same id, and re-storing it
    /// is a no-op write of identical content.
    ///
    /// # Errors
    /// Returns [`ArchiveError::Io`] when the write fails.
    pub async fn put(&self, bytes: &[u8]) -> Result<ContentId, ArchiveError> {
        let id = content_id_bytes(bytes);
        let key = Self::key(&id);
        self.blob
            .put(&key, bytes.to_vec())
            .await
            .map_err(|source| ArchiveError::Io { key, source })?;
        Ok(id)
    }

    /// Fetch archived bytes by content id.
    ///
    /// # Errors
    /// Returns [`ArchiveError::NotFound`] when the id was never archived, or
    /// [`ArchiveError::Io`] when the read fails.
    pub async fn get(&self, id: &ContentId) -> Result<Vec<u8>, ArchiveError> {
        let key = Self::key(id);
        match self.blob.get(&key).await {
            Ok(Some(bytes)) => Ok(bytes.to_vec()),
            Ok(None) => Err(ArchiveError::NotFound(id.clone())),
            Err(source) => Err(ArchiveError::Io { key, source }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("paralens-incentives-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[tokio::test]
    async fn round_trips_bytes_under_a_stable_id() {
        let root = temp_root("archive-roundtrip");
        let archive = Archive::new(BlobStore::local(&root).expect("local blob"));

        let body = br#"{"a":1}"#;
        let id = archive.put(body).await.expect("put");
        assert_eq!(archive.get(&id).await.expect("get"), body.to_vec());

        // Same bytes, same id: the archive is content-addressed, so re-fetching
        // a body cannot create a second snapshot.
        assert_eq!(archive.put(body).await.expect("put again"), id);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn distinct_bodies_get_distinct_ids() {
        let root = temp_root("archive-distinct");
        let archive = Archive::new(BlobStore::local(&root).expect("local blob"));
        let first = archive.put(br#"{"a":1}"#).await.expect("put");
        let second = archive.put(br#"{"a":2}"#).await.expect("put");
        assert_ne!(first, second);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn missing_snapshot_is_not_found() {
        let root = temp_root("archive-missing");
        let archive = Archive::new(BlobStore::local(&root).expect("local blob"));
        let missing = ContentId::from_raw("blake3:deadbeef");
        assert!(matches!(
            archive.get(&missing).await,
            Err(ArchiveError::NotFound(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}
