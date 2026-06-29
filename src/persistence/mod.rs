//! Optional Postgres persistence for wallet analysis products.
//!
//! Core transaction analysis remains pure after L0. This module only persists
//! completed L6 outcomes and downstream accounting state when `DATABASE_URL` is
//! configured.

use alloy_primitives::Address;
use anyhow::Context;
use serde_json::Value;
use sqlx::{PgPool, Row};

use crate::position_accounting::replay::ReplayRecord;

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
                chain_id, tx_hash, block_number, block_hash, tx_index, wallet_address, outcome
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (chain_id, tx_hash) DO UPDATE SET
                block_number = EXCLUDED.block_number,
                block_hash = EXCLUDED.block_hash,
                tx_index = EXCLUDED.tx_index,
                wallet_address = EXCLUDED.wallet_address,
                outcome = EXCLUDED.outcome
            "#,
        )
        .bind(record.chain_id as i64)
        .bind(tx_hash)
        .bind(record.block_number as i64)
        .bind(format!("{:#x}", record.block_hash))
        .bind(record.tx_index as i32)
        .bind(wallet.map(|address| format!("{address:#x}")))
        .bind(outcome)
        .execute(&self.pool)
        .await
        .context("persist tx_outcomes")?;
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
