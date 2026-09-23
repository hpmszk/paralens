//! Optional Postgres persistence for wallet analysis products.
//!
//! Core transaction analysis remains pure after L0. This module only persists
//! completed L6 outcomes and downstream accounting state when `DATABASE_URL` is
//! configured.

use alloy_primitives::Address;
use anyhow::Context;
use serde_json::Value;
use sqlx::{PgPool, Row};

use crate::position_accounting::event::RealizationEvent;
use crate::position_accounting::replay::ReplayRecord;
use crate::position_accounting::state::{AccountingSubject, PositionAccount};
use crate::position_accounting::storage::PositionStore;
use crate::position_accounting::PgPositionStore;

#[derive(Clone)]
pub struct Persistence {
    pool: PgPool,
}

impl std::fmt::Debug for Persistence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Persistence").finish_non_exhaustive()
    }
}

impl Persistence {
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
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("run database migrations")?;
        Ok(Some(Self { pool }))
    }

    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn persist_replay_record(
        &self,
        wallet: Option<Address>,
        record: &ReplayRecord,
    ) -> anyhow::Result<()> {
        let tx_hash = record.report_hash.clone();
        let outcome = serde_json::to_value(&record.outcome).context("serialize L6 outcome")?;
        sqlx::query(
            r#"
            INSERT INTO tx_outcomes (
                chain_id, tx_hash, block_number, block_hash, tx_index, wallet_address, outcome,
                classifier_version
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (chain_id, tx_hash) DO UPDATE SET
                block_number = EXCLUDED.block_number,
                block_hash = EXCLUDED.block_hash,
                tx_index = EXCLUDED.tx_index,
                wallet_address = EXCLUDED.wallet_address,
                outcome = EXCLUDED.outcome,
                classifier_version = EXCLUDED.classifier_version
            "#,
        )
        .bind(record.chain_id as i64)
        .bind(tx_hash)
        .bind(record.block_number as i64)
        .bind(format!("{:#x}", record.block_hash))
        .bind(record.tx_index as i32)
        .bind(wallet.map(|address| format!("{address:#x}")))
        .bind(outcome)
        .bind(crate::classify::CLASSIFIER_VERSION as i32)
        .execute(&self.pool)
        .await
        .context("persist tx_outcomes")?;
        Ok(())
    }

    /// Persist the realization events of one replay. Idempotent per disposal
    /// report: rows for a (subject, report) pair are replaced, not duplicated,
    /// so re-running a wallet fetch over the same window converges. Returns the
    /// number of rows written.
    /// Persist protocol position balances for one subject.
    ///
    /// Goes through [`PgPositionStore`] rather than issuing its own SQL: the
    /// store owns the `position_accounts` key and conflict semantics, and a
    /// second write path here would be free to drift from the one that replay
    /// and reorg-rewind use.
    ///
    /// Returns the number of accounts written. Requires a multi-threaded
    /// runtime — the store's sync trait bridges into sqlx with
    /// `block_in_place`.
    pub async fn persist_position_accounts(
        &self,
        policy_id: &str,
        subject: &AccountingSubject,
        accounts: &[PositionAccount],
    ) -> anyhow::Result<usize> {
        if accounts.is_empty() {
            return Ok(0);
        }
        let mut store = PgPositionStore::new(self.pool.clone(), policy_id, subject.clone());
        let mut written = 0usize;
        for account in accounts {
            // `StoreError` is a plain enum, not a `std::error::Error`, so it
            // cannot ride `.context()`.
            store
                .upsert_position_account(account.clone())
                .map_err(|err| anyhow::anyhow!("upsert position account: {err:?}"))?;
            written += 1;
        }
        Ok(written)
    }

    pub async fn persist_realization_events(
        &self,
        chain_id: u64,
        events: &[RealizationEvent],
    ) -> anyhow::Result<u64> {
        if events.is_empty() {
            return Ok(0);
        }
        let mut tx = self.pool.begin().await.context("begin transaction")?;
        let subjects: Vec<String> = events
            .iter()
            .map(|event| format!("{:#x}", event.subject))
            .collect();
        let hashes: Vec<String> = events
            .iter()
            .map(|event| event.disposal_report_hash.clone())
            .collect();
        sqlx::query(
            r#"
            DELETE FROM realization_events
            WHERE chain_id = $1 AND subject_address = ANY($2) AND disposal_report_hash = ANY($3)
            "#,
        )
        .bind(chain_id as i64)
        .bind(&subjects)
        .bind(&hashes)
        .execute(&mut *tx)
        .await
        .context("clear prior realization events")?;
        for event in events {
            let value = serde_json::to_value(event).context("serialize realization event")?;
            sqlx::query(
                r#"
                INSERT INTO realization_events (
                    chain_id, subject_address, disposal_report_hash, asset, block_number, event
                )
                VALUES ($1, $2, $3, $4, $5, $6)
                "#,
            )
            .bind(chain_id as i64)
            .bind(format!("{:#x}", event.subject))
            .bind(&event.disposal_report_hash)
            .bind(format!("{:#x}", event.asset))
            .bind(event.disposal_block as i64)
            .bind(value)
            .execute(&mut *tx)
            .await
            .context("persist realization event")?;
        }
        tx.commit().await.context("commit realization events")?;
        Ok(events.len() as u64)
    }

    /// Open a `wallet_runs` row bracketing a replay. Returns the run id to pass
    /// to [`Self::complete_wallet_run`]; a row left in `running` marks a run
    /// that died mid-flight.
    pub async fn begin_wallet_run(
        &self,
        wallet: &str,
        chain_id: u64,
        from_block: u64,
        to_block_excl: Option<u64>,
        query_id: Option<&str>,
    ) -> anyhow::Result<i64> {
        let row = sqlx::query(
            r#"
            INSERT INTO wallet_runs (wallet_address, chain_id, from_block, to_block_excl, query_id, status)
            VALUES ($1, $2, $3, $4, $5, 'running')
            RETURNING id
            "#,
        )
        .bind(wallet)
        .bind(chain_id as i64)
        .bind(from_block as i64)
        .bind(to_block_excl.map(|block| block as i64))
        .bind(query_id)
        .fetch_one(&self.pool)
        .await
        .context("begin wallet run")?;
        Ok(row.get("id"))
    }

    pub async fn complete_wallet_run(&self, run_id: i64, status: &str) -> anyhow::Result<()> {
        sqlx::query("UPDATE wallet_runs SET status = $2, completed_at = now() WHERE id = $1")
            .bind(run_id)
            .bind(status)
            .execute(&self.pool)
            .await
            .context("complete wallet run")?;
        Ok(())
    }

    /// Upsert a materialized wallet profile from a completed [`WalletAnalysis`].
    /// One row per `(chain_id, address)`; a fresher run overwrites, carrying the
    /// full serialized analysis in `profile_json` and the flat ranking columns.
    pub async fn upsert_wallet_profile(
        &self,
        chain_id: u64,
        analysis: &crate::wallet_engine::WalletAnalysis,
    ) -> anyhow::Result<()> {
        let profile_json = serde_json::to_value(analysis).context("serialize wallet analysis")?;
        let features: Vec<f64> = analysis.features.to_vec();
        let mut tags: Vec<String> = Vec::new();
        if analysis.classification.smart_money_promoted {
            tags.push("smart-money".to_string());
        }
        for p in analysis.intel.protocols.top_protocols.iter().take(3) {
            tags.push(p.label.clone());
        }
        sqlx::query(
            r#"
            INSERT INTO wallets (
                chain_id, address, primary_kind, confidence, tags, tx_count,
                realized_pnl_usd, unrealized_sellable_usd, total_pnl_usd,
                first_block, last_block, feature_vector, engine_version, profile_json
            )
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
            ON CONFLICT (chain_id, address) DO UPDATE SET
                primary_kind = EXCLUDED.primary_kind,
                confidence = EXCLUDED.confidence,
                tags = EXCLUDED.tags,
                tx_count = EXCLUDED.tx_count,
                realized_pnl_usd = EXCLUDED.realized_pnl_usd,
                unrealized_sellable_usd = EXCLUDED.unrealized_sellable_usd,
                total_pnl_usd = EXCLUDED.total_pnl_usd,
                first_block = EXCLUDED.first_block,
                last_block = EXCLUDED.last_block,
                feature_vector = EXCLUDED.feature_vector,
                engine_version = EXCLUDED.engine_version,
                profile_json = EXCLUDED.profile_json,
                updated_at = now()
            "#,
        )
        .bind(chain_id as i64)
        .bind(&analysis.wallet)
        .bind(analysis.classification.primary_kind.as_str())
        .bind(analysis.classification.confidence_pct as i32)
        .bind(&tags)
        .bind(analysis.intel.observation.tx_count as i32)
        .bind(analysis.economics.realized_usd)
        .bind(analysis.economics.unrealized_sellable_usd)
        .bind(analysis.economics.total_pnl_usd)
        .bind(analysis.intel.observation.block_start as i64)
        .bind(analysis.intel.observation.block_end as i64)
        .bind(&features)
        .bind(analysis.engine_version as i32)
        .bind(profile_json)
        .execute(&self.pool)
        .await
        .context("persist wallet profile")?;
        Ok(())
    }

    pub async fn load_latest_outcome_json(
        &self,
        chain_id: u64,
        tx_hash: &str,
    ) -> anyhow::Result<Option<Value>> {
        let row = sqlx::query(
            "SELECT outcome FROM tx_outcomes WHERE chain_id = $1 AND tx_hash = $2 LIMIT 1",
        )
        .bind(chain_id as i64)
        .bind(tx_hash)
        .fetch_optional(&self.pool)
        .await
        .context("load tx_outcomes")?;
        Ok(row.map(|row| row.get("outcome")))
    }
}
