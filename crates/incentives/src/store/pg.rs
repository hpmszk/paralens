//! Optional Postgres run store.

use anyhow::Context;
use async_trait::async_trait;
use sqlx::{PgPool, Row};

use crate::program::Program;
use crate::report::artifact::{CampaignReport, RunSummary};
use crate::run::cohort::CohortReport;
use crate::run::verify::VerifyReport;
use crate::store::{
    CohortStore, ProgramStore, RunStore, StoreError, StoredCohort, StoredVerify, VerifyStore,
};

/// Migrations table for this crate.
///
/// **Load-bearing, not cosmetic.** `sqlx`'s default table is `_sqlx_migrations`,
/// shared by every crate that migrates against the same database. `Migrator`
/// validates that *every* applied row resolves to a known migration, and
/// `ignore_missing` defaults to false — so if this crate wrote its versions into
/// the shared table, the wallet layer's next `Persistence::from_env()` would
/// fail with `VersionMissing`. A separate table leaves that crate untouched.
const MIGRATIONS_TABLE: &str = "_sqlx_migrations_incentives";

#[derive(Clone)]
pub struct PgRunStore {
    pool: PgPool,
}

impl std::fmt::Debug for PgRunStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgRunStore").finish_non_exhaustive()
    }
}

impl PgRunStore {
    /// Connect and migrate when `DATABASE_URL` is set; otherwise `Ok(None)`, so
    /// callers fall back to the file store with no configuration.
    ///
    /// # Errors
    /// Returns an error when the URL is set but unusable.
    pub async fn from_env() -> anyhow::Result<Option<Self>> {
        let Some(database_url) = std::env::var("DATABASE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
        else {
            return Ok(None);
        };
        let pool = PgPool::connect(&database_url)
            .await
            .context("connect DATABASE_URL")?;
        let mut migrator = sqlx::migrate!("./migrations");
        migrator.dangerous_set_table_name(MIGRATIONS_TABLE);
        migrator
            .run(&pool)
            .await
            .context("run incentives migrations")?;
        Ok(Some(Self { pool }))
    }

    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[async_trait]
impl RunStore for PgRunStore {
    async fn put_run(&self, report: &CampaignReport) -> Result<(), StoreError> {
        let payload =
            serde_json::to_value(report).map_err(|error| StoreError::Backend(error.to_string()))?;
        sqlx::query(
            r#"
            INSERT INTO incentive_runs (run_id, campaign_id, compute_chain_id, output_hash, report)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (run_id) DO UPDATE SET
                campaign_id = EXCLUDED.campaign_id,
                compute_chain_id = EXCLUDED.compute_chain_id,
                output_hash = EXCLUDED.output_hash,
                report = EXCLUDED.report,
                updated_at = now()
            "#,
        )
        .bind(&report.run_id)
        .bind(&report.pins.campaign_id)
        .bind(report.pins.compute_chain_id as i64)
        .bind(&report.output_hash)
        .bind(&payload)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }

    async fn load_run(&self, run_id: &str) -> Result<Option<CampaignReport>, StoreError> {
        let row = sqlx::query("SELECT report FROM incentive_runs WHERE run_id = $1")
            .bind(run_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        let Some(row) = row else { return Ok(None) };
        let payload: serde_json::Value = row
            .try_get("report")
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        serde_json::from_value(payload)
            .map(Some)
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn list_runs(&self) -> Result<Vec<RunSummary>, StoreError> {
        // The summary is derived from the report rather than from indexed
        // columns, so the file and Postgres backends cannot drift into
        // describing the same run differently.
        let rows = sqlx::query(
            "SELECT report, EXTRACT(EPOCH FROM updated_at)::bigint AS stored_at \
             FROM incentive_runs",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;

        rows.into_iter()
            .map(|row| {
                let payload: serde_json::Value = row
                    .try_get("report")
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                let report: CampaignReport = serde_json::from_value(payload)
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                let mut summary = report.summarize();
                summary.stored_at = row.try_get::<Option<i64>, _>("stored_at").ok().flatten();
                Ok(summary)
            })
            .collect()
    }
}

#[async_trait]
impl CohortStore for PgRunStore {
    async fn put_cohort(&self, report: &CohortReport) -> Result<(), StoreError> {
        let payload =
            serde_json::to_value(report).map_err(|error| StoreError::Backend(error.to_string()))?;
        sqlx::query(
            r#"
            INSERT INTO incentive_cohort_runs
                (run_id, campaign_id, chain_id, output_hash, retention_is_final, report)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (run_id) DO UPDATE SET
                campaign_id = EXCLUDED.campaign_id,
                chain_id = EXCLUDED.chain_id,
                output_hash = EXCLUDED.output_hash,
                retention_is_final = EXCLUDED.retention_is_final,
                report = EXCLUDED.report,
                updated_at = now()
            "#,
        )
        .bind(&report.run_id)
        .bind(&report.campaign_id)
        .bind(report.chain_id as i64)
        .bind(&report.output_hash)
        .bind(report.retention_is_final)
        .bind(&payload)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }

    async fn load_cohort(&self, run_id: &str) -> Result<Option<CohortReport>, StoreError> {
        let row = sqlx::query("SELECT report FROM incentive_cohort_runs WHERE run_id = $1")
            .bind(run_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        let Some(row) = row else { return Ok(None) };
        let payload: serde_json::Value = row
            .try_get("report")
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        serde_json::from_value(payload)
            .map(Some)
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn cohorts_for_campaign(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<StoredCohort>, StoreError> {
        self.cohort_rows(Some(campaign_id)).await
    }

    async fn list_cohorts(&self) -> Result<Vec<StoredCohort>, StoreError> {
        self.cohort_rows(None).await
    }
}

impl PgRunStore {
    /// Write a run carrying the write time another store recorded for it.
    ///
    /// For moving a store, not for new runs: chronology is `stored_at` and
    /// nothing else (a run id orders nothing), so a copy stamped with the copy
    /// time would tie every rerun of a window and let a superseded run surface
    /// as the latest.
    pub async fn import_run(
        &self,
        report: &CampaignReport,
        stored_at: Option<i64>,
    ) -> Result<(), StoreError> {
        let payload =
            serde_json::to_value(report).map_err(|error| StoreError::Backend(error.to_string()))?;
        sqlx::query(
            r#"
            INSERT INTO incentive_runs
                (run_id, campaign_id, compute_chain_id, output_hash, report, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5,
                    COALESCE(to_timestamp($6), now()), COALESCE(to_timestamp($6), now()))
            ON CONFLICT (run_id) DO UPDATE SET
                campaign_id = EXCLUDED.campaign_id,
                compute_chain_id = EXCLUDED.compute_chain_id,
                output_hash = EXCLUDED.output_hash,
                report = EXCLUDED.report,
                updated_at = EXCLUDED.updated_at
            "#,
        )
        .bind(&report.run_id)
        .bind(&report.pins.campaign_id)
        .bind(report.pins.compute_chain_id as i64)
        .bind(&report.output_hash)
        .bind(&payload)
        .bind(stored_at.map(|seconds| seconds as f64))
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }

    /// [`Self::import_run`] for cohort runs, for the same reason.
    pub async fn import_cohort(
        &self,
        report: &CohortReport,
        stored_at: Option<i64>,
    ) -> Result<(), StoreError> {
        let payload =
            serde_json::to_value(report).map_err(|error| StoreError::Backend(error.to_string()))?;
        sqlx::query(
            r#"
            INSERT INTO incentive_cohort_runs
                (run_id, campaign_id, chain_id, output_hash, retention_is_final, report,
                 created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6,
                    COALESCE(to_timestamp($7), now()), COALESCE(to_timestamp($7), now()))
            ON CONFLICT (run_id) DO UPDATE SET
                campaign_id = EXCLUDED.campaign_id,
                chain_id = EXCLUDED.chain_id,
                output_hash = EXCLUDED.output_hash,
                retention_is_final = EXCLUDED.retention_is_final,
                report = EXCLUDED.report,
                updated_at = EXCLUDED.updated_at
            "#,
        )
        .bind(&report.run_id)
        .bind(&report.campaign_id)
        .bind(report.chain_id as i64)
        .bind(&report.output_hash)
        .bind(report.retention_is_final)
        .bind(&payload)
        .bind(stored_at.map(|seconds| seconds as f64))
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }

    /// Cohort rows, optionally narrowed to one campaign. Postgres can filter,
    /// so unlike the blob backend this is a real index lookup rather than a scan.
    async fn cohort_rows(
        &self,
        campaign_id: Option<&str>,
    ) -> Result<Vec<StoredCohort>, StoreError> {
        let rows = sqlx::query(
            "SELECT report, EXTRACT(EPOCH FROM updated_at)::bigint AS stored_at \
             FROM incentive_cohort_runs \
             WHERE $1::text IS NULL OR lower(campaign_id) = lower($1) \
             ORDER BY updated_at DESC",
        )
        .bind(campaign_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;

        rows.into_iter()
            .map(|row| {
                let payload: serde_json::Value = row
                    .try_get("report")
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                let report: CohortReport = serde_json::from_value(payload)
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                Ok(StoredCohort {
                    report,
                    stored_at: row.try_get::<Option<i64>, _>("stored_at").ok().flatten(),
                })
            })
            .collect()
    }
}

#[async_trait]
impl ProgramStore for PgRunStore {
    async fn put_program(&self, program: &Program) -> Result<(), StoreError> {
        let payload = serde_json::to_value(program)
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        sqlx::query(
            r#"
            INSERT INTO incentive_programs (slug, program)
            VALUES ($1, $2)
            ON CONFLICT (slug) DO UPDATE SET
                program = EXCLUDED.program,
                updated_at = now()
            "#,
        )
        .bind(&program.slug)
        .bind(&payload)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }

    async fn load_program(&self, slug: &str) -> Result<Option<Program>, StoreError> {
        let row = sqlx::query("SELECT program FROM incentive_programs WHERE slug = $1")
            .bind(slug)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        let Some(row) = row else { return Ok(None) };
        let payload: serde_json::Value = row
            .try_get("program")
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        serde_json::from_value(payload)
            .map(Some)
            .map_err(|error| StoreError::Backend(error.to_string()))
    }

    async fn list_programs(&self) -> Result<Vec<Program>, StoreError> {
        let rows = sqlx::query("SELECT program FROM incentive_programs ORDER BY slug")
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        rows.into_iter()
            .map(|row| {
                let payload: serde_json::Value = row
                    .try_get("program")
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                serde_json::from_value(payload)
                    .map_err(|error| StoreError::Backend(error.to_string()))
            })
            .collect()
    }

    async fn delete_program(&self, slug: &str) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM incentive_programs WHERE slug = $1")
            .bind(slug)
            .execute(&self.pool)
            .await
            .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }
}

#[async_trait]
impl VerifyStore for PgRunStore {
    async fn put_verify(&self, report: &VerifyReport) -> Result<(), StoreError> {
        let payload =
            serde_json::to_value(report).map_err(|error| StoreError::Backend(error.to_string()))?;
        sqlx::query(
            r#"
            INSERT INTO incentive_verify_runs
                (run_id, campaign_id, chain_id, merkl_root, output_hash, findings, report)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (run_id) DO UPDATE SET
                campaign_id = EXCLUDED.campaign_id,
                chain_id = EXCLUDED.chain_id,
                merkl_root = EXCLUDED.merkl_root,
                output_hash = EXCLUDED.output_hash,
                findings = EXCLUDED.findings,
                report = EXCLUDED.report,
                updated_at = now()
            "#,
        )
        .bind(&report.run_id)
        .bind(&report.campaign_id)
        .bind(report.chain_id as i64)
        .bind(&report.merkl_root)
        .bind(&report.output_hash)
        .bind(report.findings as i64)
        .bind(&payload)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok(())
    }

    async fn list_verifies(&self) -> Result<Vec<StoredVerify>, StoreError> {
        let rows = sqlx::query(
            "SELECT report, EXTRACT(EPOCH FROM updated_at)::bigint AS stored_at \
             FROM incentive_verify_runs ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::Backend(error.to_string()))?;

        rows.into_iter()
            .map(|row| {
                let payload: serde_json::Value = row
                    .try_get("report")
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                let report: VerifyReport = serde_json::from_value(payload)
                    .map_err(|error| StoreError::Backend(error.to_string()))?;
                Ok(StoredVerify {
                    report,
                    stored_at: row.try_get::<Option<i64>, _>("stored_at").ok().flatten(),
                })
            })
            .collect()
    }
}
