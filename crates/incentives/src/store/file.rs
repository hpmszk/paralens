//! Blob-backed run store — the always-available backend.

use async_trait::async_trait;
use paralens::datastore::BlobStore;

use crate::report::artifact::{CampaignReport, RunSummary};
use crate::run::cohort::CohortReport;
use crate::store::{CohortStore, RunStore, StoreError, StoredCohort};

const PREFIX: &str = "incentives/runs";
const COHORT_PREFIX: &str = "incentives/cohorts";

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

    fn cohort_key(run_id: &str) -> String {
        format!("{COHORT_PREFIX}/{}.json", run_id.replace(':', "_"))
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

    async fn list_runs(&self) -> Result<Vec<RunSummary>, StoreError> {
        let keys = self
            .blob
            .list_with_modified(PREFIX)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;

        let mut summaries = Vec::with_capacity(keys.len());
        for (key, modified) in keys {
            if !key.ends_with(".json") {
                continue;
            }
            let Some(bytes) = self
                .blob
                .get(&key)
                .await
                .map_err(|error| StoreError::Backend(error.to_string()))?
            else {
                // Listed then vanished, or a concurrent writer mid-put. A
                // missing blob is not a reason to fail the whole listing.
                continue;
            };
            let report: CampaignReport = serde_json::from_slice(&bytes)
                .map_err(|error| StoreError::Backend(format!("{key}: {error}")))?;
            let mut summary = report.summarize();
            summary.stored_at = Some(modified);
            summaries.push(summary);
        }
        Ok(summaries)
    }
}

#[async_trait]
impl CohortStore for FileRunStore {
    async fn put_cohort(&self, report: &CohortReport) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec_pretty(report)
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        self.blob
            .put(Self::cohort_key(&report.run_id), bytes)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn load_cohort(&self, run_id: &str) -> Result<Option<CohortReport>, StoreError> {
        match self.blob.get(Self::cohort_key(run_id)).await {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| StoreError::Backend(error.to_string())),
            Ok(None) => Ok(None),
            Err(error) => Err(StoreError::Backend(error.to_string())),
        }
    }

    async fn cohorts_for_campaign(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<StoredCohort>, StoreError> {
        let mut all = self.list_cohorts().await?;
        all.retain(|entry| entry.report.campaign_id.eq_ignore_ascii_case(campaign_id));
        Ok(all)
    }

    async fn list_cohorts(&self) -> Result<Vec<StoredCohort>, StoreError> {
        // The blob layout is keyed by run id, not by campaign, so selecting a
        // campaign means reading the set. Cohort runs are few — one per
        // campaign per post window — so this stays cheap where a per-recipient
        // listing would not.
        let keys = self
            .blob
            .list_with_modified(COHORT_PREFIX)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;

        let mut found = Vec::new();
        for (key, modified) in keys {
            if !key.ends_with(".json") {
                continue;
            }
            let Some(bytes) = self
                .blob
                .get(&key)
                .await
                .map_err(|error| StoreError::Backend(error.to_string()))?
            else {
                continue;
            };
            let report: CohortReport = serde_json::from_slice(&bytes)
                .map_err(|error| StoreError::Backend(format!("{key}: {error}")))?;
            found.push(StoredCohort {
                report,
                stored_at: Some(modified),
            });
        }
        found.sort_by_key(|entry| std::cmp::Reverse(entry.stored_at));
        Ok(found)
    }
}
