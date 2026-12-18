//! Run persistence.
//!
//! Files first: with no `DATABASE_URL` the whole crate runs against the blob
//! store, exactly as the wallet layer degrades. Postgres is an optional second
//! backend behind the same trait, so CI needs no database.

pub mod file;
pub mod pg;

use async_trait::async_trait;

use crate::program::Program;
use crate::report::artifact::{CampaignReport, RunSummary};
use crate::run::cohort::CohortReport;
use crate::run::verify::VerifyReport;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    NotFound,
    Backend(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("run not found"),
            Self::Backend(detail) => write!(f, "store backend: {detail}"),
        }
    }
}

impl std::error::Error for StoreError {}

#[async_trait]
pub trait RunStore: Send + Sync {
    /// Persist a run. Idempotent: writing the same run twice must replace, not
    /// duplicate, because a replay writes the run it just reproduced.
    async fn put_run(&self, report: &CampaignReport) -> Result<(), StoreError>;

    async fn load_run(&self, run_id: &str) -> Result<Option<CampaignReport>, StoreError>;

    /// Every stored run, projected to its list form.
    ///
    /// Returns summaries rather than reports because a listing that loaded
    /// every recipient of every run would move megabytes to render a table.
    /// Ordering is the backend's; callers that need a stable order sort.
    async fn list_runs(&self) -> Result<Vec<RunSummary>, StoreError>;
}

/// Persistence for cohort runs.
///
/// A separate trait rather than more methods on [`RunStore`] because the two
/// artifacts answer different questions and are produced by different commands.
/// Both backends implement both, so a caller still holds one store object.
#[async_trait]
pub trait CohortStore: Send + Sync {
    /// Persist a cohort run. Idempotent on `run_id`, which is the content id of
    /// `(campaign, chain, windows)` — so re-running the same campaign over the
    /// same three windows replaces, while a later post window writes a new run.
    async fn put_cohort(&self, report: &CohortReport) -> Result<(), StoreError>;

    async fn load_cohort(&self, run_id: &str) -> Result<Option<CohortReport>, StoreError>;

    /// Every cohort run for one campaign, newest write first.
    ///
    /// Returns whole reports rather than a summary: a cohort run holds at most
    /// a few dozen reconstructed recipients, so there is no listing weight to
    /// avoid and no second shape to keep in step with the first.
    async fn cohorts_for_campaign(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<StoredCohort>, StoreError>;

    /// Every stored cohort run, newest write first.
    ///
    /// One scan. Asking per campaign meant re-scanning the whole store once per
    /// campaign to answer a question about all of them.
    async fn list_cohorts(&self) -> Result<Vec<StoredCohort>, StoreError>;
}

/// Persistence for verify runs: an independent reconstruction of a campaign's
/// shares, compared against what the distributor claimed under one root.
///
/// Stored beside runs and cohorts for the same reason those are separate: a
/// verify run answers a third question (*was the distribution computed as the
/// rules say?*) and has its own identity. Idempotent on `run_id`.
#[async_trait]
pub trait VerifyStore: Send + Sync {
    async fn put_verify(&self, report: &VerifyReport) -> Result<(), StoreError>;

    /// Every stored verify run, newest write first.
    async fn list_verifies(&self) -> Result<Vec<StoredVerify>, StoreError>;
}

/// A verify run with the store's own record of when it was written.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredVerify {
    pub report: VerifyReport,
    pub stored_at: Option<i64>,
}

/// Persistence for programs: which opportunities a sponsor's link reads.
///
/// Programs are curated configuration, not artifacts — nothing about them is
/// sealed or content-addressed — so writes replace in place. Both backends
/// implement it beside runs, so the operator's CLI and the read API always
/// see the same programs as the runs they select.
#[async_trait]
pub trait ProgramStore: Send + Sync {
    /// Create or replace the program with this slug.
    async fn put_program(&self, program: &Program) -> Result<(), StoreError>;

    async fn load_program(&self, slug: &str) -> Result<Option<Program>, StoreError>;

    /// Every program, by slug.
    async fn list_programs(&self) -> Result<Vec<Program>, StoreError>;

    /// Remove a program. Idempotent; its runs are untouched.
    async fn delete_program(&self, slug: &str) -> Result<(), StoreError>;
}

/// A cohort run with the store's own record of when it was written.
///
/// Same reasoning as [`RunSummary::stored_at`]: the artifact is content
/// addressed and says nothing about when it was produced, so chronology is the
/// store's to report.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredCohort {
    pub report: CohortReport,
    pub stored_at: Option<i64>,
}
