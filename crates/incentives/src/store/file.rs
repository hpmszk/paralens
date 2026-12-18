//! Blob-backed run store — the always-available backend.

use async_trait::async_trait;
use paralens_txn::datastore::BlobStore;

use crate::program::Program;
use crate::report::artifact::{CampaignReport, RunSummary};
use crate::run::cohort::CohortReport;
use crate::run::verify::VerifyReport;
use crate::store::{
    CohortStore, ProgramStore, RunStore, StoreError, StoredCohort, StoredVerify, VerifyStore,
};

const PREFIX: &str = "incentives/runs";
const COHORT_PREFIX: &str = "incentives/cohorts";
const PROGRAM_PREFIX: &str = "incentives/programs";
const VERIFY_PREFIX: &str = "incentives/verify";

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

    /// Slugs are validated DNS labels, so they are safe as key segments; one
    /// that is not is refused rather than escaped.
    fn program_key(slug: &str) -> Result<String, StoreError> {
        crate::program::validate_slug(slug)
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(format!("{PROGRAM_PREFIX}/{slug}.json"))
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

#[async_trait]
impl ProgramStore for FileRunStore {
    async fn put_program(&self, program: &Program) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec_pretty(program)
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        self.blob
            .put(Self::program_key(&program.slug)?, bytes)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn load_program(&self, slug: &str) -> Result<Option<Program>, StoreError> {
        // An invalid slug names no program; it is not a backend failure.
        let Ok(key) = Self::program_key(slug) else {
            return Ok(None);
        };
        match self.blob.get(key).await {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| StoreError::Backend(error.to_string())),
            Ok(None) => Ok(None),
            Err(error) => Err(StoreError::Backend(error.to_string())),
        }
    }

    async fn list_programs(&self) -> Result<Vec<Program>, StoreError> {
        let keys = self
            .blob
            .list(PROGRAM_PREFIX)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        let mut programs = Vec::new();
        for key in keys.into_iter().filter(|key| key.ends_with(".json")) {
            let Some(bytes) = self
                .blob
                .get(&key)
                .await
                .map_err(|error| StoreError::Backend(error.to_string()))?
            else {
                continue;
            };
            programs.push(
                serde_json::from_slice(&bytes)
                    .map_err(|error| StoreError::Backend(format!("{key}: {error}")))?,
            );
        }
        programs.sort_by(|left: &Program, right: &Program| left.slug.cmp(&right.slug));
        Ok(programs)
    }

    async fn delete_program(&self, slug: &str) -> Result<(), StoreError> {
        let Ok(key) = Self::program_key(slug) else {
            return Ok(());
        };
        self.blob
            .delete(key)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))
    }
}

#[async_trait]
impl VerifyStore for FileRunStore {
    async fn put_verify(&self, report: &VerifyReport) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec_pretty(report)
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        let key = format!("{VERIFY_PREFIX}/{}.json", report.run_id.replace(':', "_"));
        self.blob
            .put(key, bytes)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn list_verifies(&self) -> Result<Vec<StoredVerify>, StoreError> {
        let keys = self
            .blob
            .list_with_modified(VERIFY_PREFIX)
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
            let report: VerifyReport = serde_json::from_slice(&bytes)
                .map_err(|error| StoreError::Backend(format!("{key}: {error}")))?;
            found.push(StoredVerify {
                report,
                stored_at: Some(modified),
            });
        }
        found.sort_by_key(|entry| std::cmp::Reverse(entry.stored_at));
        Ok(found)
    }
}
