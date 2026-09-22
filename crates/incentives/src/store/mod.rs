//! Run persistence.
//!
//! Files first: with no `DATABASE_URL` the whole crate runs against the blob
//! store, exactly as the wallet layer degrades. Postgres is an optional second
//! backend behind the same trait, so CI needs no database.

pub mod file;
pub mod pg;

use async_trait::async_trait;

use crate::report::artifact::CampaignReport;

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
}
