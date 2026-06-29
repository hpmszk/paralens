//! Postgres-backed [`PositionStore`] implementation.
//!
//! The replay traits are synchronous today, so this adapter bridges into sqlx
//! with `block_in_place`. It is intended for wallet-worker/server runtimes, not
//! for the pure core/corpus path.

use alloy_primitives::Address;
use sqlx::{PgPool, Row};

use crate::l2_ledger::tvfg::LaneId;
use crate::position_accounting::replay::ReplayCursor;
use crate::position_accounting::state::{AccountingSubject, InventoryAccount, PositionAccount};
use crate::position_accounting::storage::{PositionStore, StoreError};

#[derive(Debug, Clone)]
pub struct PgPositionStore {
    pool: PgPool,
    policy_id: String,
    subject: AccountingSubject,
}

impl PgPositionStore {
    #[must_use]
    pub fn new(pool: PgPool, policy_id: impl Into<String>, subject: AccountingSubject) -> Self {
        Self {
            pool,
            policy_id: policy_id.into(),
            subject,
        }
    }

    fn run<T>(
        &self,
        fut: impl std::future::Future<Output = Result<T, sqlx::Error>>,
    ) -> Result<T, StoreError> {
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current()
                .block_on(fut)
                .map_err(|err| StoreError::Backend(err.to_string()))
        })
    }
}

impl PositionStore for PgPositionStore {
    fn replay_cursor(&self) -> Result<Option<ReplayCursor>, StoreError> {
        let subject = format!("{:#x}", self.subject.address);
        let row = self.run(
            sqlx::query(
                "SELECT cursor FROM replay_cursor WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3",
            )
            .bind(&self.policy_id)
            .bind(self.subject.chain_id as i64)
            .bind(subject)
            .fetch_optional(&self.pool),
        )?;
        row.map(|row| {
            serde_json::from_value(row.get("cursor"))
                .map_err(|err| StoreError::Backend(format!("decode replay cursor: {err}")))
        })
        .transpose()
    }

    fn put_replay_cursor(&mut self, cursor: ReplayCursor) -> Result<(), StoreError> {
        let subject = format!("{:#x}", self.subject.address);
        let value = serde_json::to_value(&cursor)
            .map_err(|err| StoreError::Backend(format!("encode replay cursor: {err}")))?;
        self.run(
            sqlx::query(
                r#"
                INSERT INTO replay_cursor (policy_id, chain_id, subject_address, cursor)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (policy_id, chain_id, subject_address) DO UPDATE SET
                    cursor = EXCLUDED.cursor,
                    updated_at = now()
                "#,
            )
            .bind(&self.policy_id)
            .bind(cursor.chain_id as i64)
            .bind(subject)
            .bind(value)
            .execute(&self.pool),
        )?;
        Ok(())
    }

    fn inventory_accounts(
        &self,
        subject: &AccountingSubject,
    ) -> Result<Vec<InventoryAccount>, StoreError> {
        let rows = self.run(
            sqlx::query(
                "SELECT account FROM inventory_accounts WHERE chain_id = $1 AND subject_address = $2 ORDER BY asset",
            )
            .bind(subject.chain_id as i64)
            .bind(format!("{:#x}", subject.address))
            .fetch_all(&self.pool),
        )?;
        rows.into_iter()
            .map(|row| {
                serde_json::from_value(row.get("account"))
                    .map_err(|err| StoreError::Backend(format!("decode inventory account: {err}")))
            })
            .collect()
    }

    fn position_accounts(
        &self,
        _subject: &AccountingSubject,
    ) -> Result<Vec<PositionAccount>, StoreError> {
        Ok(Vec::new())
    }

    fn inventory_account(
        &self,
        subject: &AccountingSubject,
        asset: LaneId,
    ) -> Result<Option<InventoryAccount>, StoreError> {
        let row = self.run(
            sqlx::query(
                "SELECT account FROM inventory_accounts WHERE chain_id = $1 AND subject_address = $2 AND asset = $3",
            )
            .bind(subject.chain_id as i64)
            .bind(format!("{:#x}", subject.address))
            .bind(format!("{asset:#x}"))
            .fetch_optional(&self.pool),
        )?;
        row.map(|row| {
            serde_json::from_value(row.get("account"))
                .map_err(|err| StoreError::Backend(format!("decode inventory account: {err}")))
        })
        .transpose()
    }

    fn upsert_inventory_account(&mut self, account: InventoryAccount) -> Result<(), StoreError> {
        let subject = account.subject.clone();
        let asset = account.asset;
        let value = serde_json::to_value(&account)
            .map_err(|err| StoreError::Backend(format!("encode inventory account: {err}")))?;
        self.run(
            sqlx::query(
                r#"
                INSERT INTO inventory_accounts (chain_id, subject_address, asset, account)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (chain_id, subject_address, asset) DO UPDATE SET
                    account = EXCLUDED.account,
                    updated_at = now()
                "#,
            )
            .bind(subject.chain_id as i64)
            .bind(format!("{:#x}", subject.address))
            .bind(format!("{asset:#x}"))
            .bind(value)
            .execute(&self.pool),
        )?;
        Ok(())
    }

    fn rewind_to_block(&mut self, _block_number: u64) -> Result<Option<ReplayCursor>, StoreError> {
        // This conservative v1 rewind resets the subject's durable replay state.
        // Workers can then replay canonical outcomes from the restored cursor.
        let subject = format!("{:#x}", self.subject.address);
        self.run(
            sqlx::query(
                "DELETE FROM inventory_accounts WHERE chain_id = $1 AND subject_address = $2",
            )
            .bind(self.subject.chain_id as i64)
            .bind(&subject)
            .execute(&self.pool),
        )?;
        self.run(
            sqlx::query(
                "DELETE FROM replay_cursor WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3",
            )
            .bind(&self.policy_id)
            .bind(self.subject.chain_id as i64)
            .bind(subject)
            .execute(&self.pool),
        )?;
        Ok(None)
    }
}

#[allow(dead_code)]
fn _address_label(address: Address) -> String {
    format!("{address:#x}")
}
