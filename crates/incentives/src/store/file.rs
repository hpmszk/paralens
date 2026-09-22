//! Blob-backed run store — the always-available backend.

use async_trait::async_trait;
use paralens::datastore::BlobStore;

use crate::report::artifact::CampaignReport;
use crate::store::{RunStore, StoreError};

const PREFIX: &str = "incentives/runs";

#[derive(Debug, Clone)]
pub struct FileRunStore {
    blob: BlobStore,
}

impl FileRunStore {
    #[must_use]
    pub fn new(blob: BlobStore) -> Self {
        Self { blob }
    }

    /// Open a store rooted at `root`, honouring `PARALENS_STORAGE_BACKEND`.
    ///
    /// # Errors
    /// Returns the io error when the backend cannot be opened.
    pub fn open(root: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
        Ok(Self::new(BlobStore::from_env(root)?))
    }

    fn key(run_id: &str) -> String {
        format!("{PREFIX}/{}.json", run_id.replace(':', "_"))
    }
}

#[async_trait]
impl RunStore for FileRunStore {
    async fn put_run(&self, report: &CampaignReport) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec_pretty(report)
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        self.blob
            .put(Self::key(&report.run_id), bytes)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn load_run(&self, run_id: &str) -> Result<Option<CampaignReport>, StoreError> {
        match self.blob.get(Self::key(run_id)).await {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| StoreError::Backend(error.to_string())),
            Ok(None) => Ok(None),
            Err(error) => Err(StoreError::Backend(error.to_string())),
        }
    }
}
