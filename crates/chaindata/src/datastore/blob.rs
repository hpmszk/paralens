//! Backend-agnostic blob storage for L0 artifacts.
//!
//! The local filesystem backend keeps dev ergonomics close to the previous
//! `.paralens_data` cache, while the S3-compatible backend lets production use
//! R2, Supabase Storage, or AWS S3 without changing callers.

use std::sync::Arc;

use bytes::Bytes;
use futures::TryStreamExt;
use object_store::aws::AmazonS3Builder;
use object_store::local::LocalFileSystem;
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};

#[derive(Clone)]
pub struct BlobStore {
    inner: Arc<dyn ObjectStore>,
}

impl std::fmt::Debug for BlobStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlobStore").finish_non_exhaustive()
    }
}

impl BlobStore {
    pub fn from_env(local_root: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
        match std::env::var("PARALENS_STORAGE_BACKEND")
            .unwrap_or_else(|_| "local".to_string())
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "local" | "fs" | "filesystem" => Self::local(local_root),
            "s3" | "r2" | "supabase" => Self::s3_compatible(),
            other => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unsupported PARALENS_STORAGE_BACKEND={other}"),
            )),
        }
    }

    pub fn local(root: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
        let root = root.as_ref();
        std::fs::create_dir_all(root)?;
        let store = LocalFileSystem::new_with_prefix(root).map_err(to_io)?;
        Ok(Self {
            inner: Arc::new(store),
        })
    }

    fn s3_compatible() -> std::io::Result<Self> {
        let bucket = non_empty_env("PARALENS_BUCKET")
            .or_else(|| non_empty_env("AWS_BUCKET"))
            .or_else(|| non_empty_env("AWS_BUCKET_NAME"))
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "PARALENS_BUCKET (or AWS_BUCKET_NAME) is required for S3 storage",
                )
            })?;
        let mut builder = AmazonS3Builder::from_env().with_bucket_name(bucket);
        if let Some(endpoint) =
            non_empty_env("PARALENS_S3_ENDPOINT").or_else(|| non_empty_env("AWS_ENDPOINT_URL"))
        {
            builder = builder.with_endpoint(endpoint);
        }
        let store = builder.build().map_err(to_io)?;
        Ok(Self {
            inner: Arc::new(store),
        })
    }

    pub async fn put(&self, key: impl AsRef<str>, bytes: impl Into<Bytes>) -> std::io::Result<()> {
        let path = object_path(key.as_ref())?;
        self.inner
            .put(&path, PutPayload::from_bytes(bytes.into()))
            .await
            .map(|_| ())
            .map_err(to_io)
    }

    pub async fn get(&self, key: impl AsRef<str>) -> std::io::Result<Option<Bytes>> {
        let path = object_path(key.as_ref())?;
        match self.inner.get(&path).await {
            Ok(result) => result.bytes().await.map(Some).map_err(to_io),
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(err) => Err(to_io(err)),
        }
    }

    /// Remove one object. Idempotent: deleting a missing key is not an error,
    /// matching S3, where a delete never reports whether the object existed.
    pub async fn delete(&self, key: impl AsRef<str>) -> std::io::Result<()> {
        let path = object_path(key.as_ref())?;
        match self.inner.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(err) => Err(to_io(err)),
        }
    }

    pub async fn exists(&self, key: impl AsRef<str>) -> std::io::Result<bool> {
        let path = object_path(key.as_ref())?;
        match self.inner.head(&path).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(err) => Err(to_io(err)),
        }
    }

    /// List keys together with each object's last-modified time, in unix
    /// seconds.
    ///
    /// Write time is the backend's, not the payload's. Callers that need to
    /// order content-addressed blobs chronologically have no other source for
    /// it: a content id says what a blob contains, never when it was written.
    pub async fn list_with_modified(
        &self,
        prefix: impl AsRef<str>,
    ) -> std::io::Result<Vec<(String, i64)>> {
        let prefix = object_path(prefix.as_ref())?;
        let metas = self
            .inner
            .list(Some(&prefix))
            .try_collect::<Vec<_>>()
            .await
            .map_err(to_io)?;
        let mut out: Vec<_> = metas
            .into_iter()
            .map(|meta| (meta.location.to_string(), meta.last_modified.timestamp()))
            .collect();
        out.sort_unstable();
        Ok(out)
    }

    pub async fn list(&self, prefix: impl AsRef<str>) -> std::io::Result<Vec<String>> {
        let prefix = object_path(prefix.as_ref())?;
        let metas = self
            .inner
            .list(Some(&prefix))
            .try_collect::<Vec<_>>()
            .await
            .map_err(to_io)?;
        let mut out: Vec<_> = metas
            .into_iter()
            .map(|meta| meta.location.to_string())
            .collect();
        out.sort_unstable();
        Ok(out)
    }
}

fn object_path(key: &str) -> std::io::Result<ObjectPath> {
    let trimmed = key.trim_start_matches('/');
    if trimmed.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "blob key cannot be empty",
        ));
    }
    ObjectPath::parse(trimmed).map_err(to_io)
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn to_io(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}
