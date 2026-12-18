//! Postgres-backed [`PositionStore`] implementation.
//!
//! The replay traits are synchronous today, so this adapter bridges into sqlx
//! with `block_in_place`. It is intended for wallet-worker/server runtimes, not
//! for the pure core/corpus path.

use sqlx::{PgPool, Row};

use crate::position_accounting::event::RealizationEvent;
use crate::position_accounting::replay::ReplayCursor;
use crate::position_accounting::state::{AccountingSubject, InventoryAccount, PositionAccount};
use crate::position_accounting::storage::{PositionStore, StoreError};
use paralens_txn::l2_ledger::tvfg::LaneId;

/// Durable checkpoints retained per (policy, chain, subject). Reorgs only ever
/// rewind a few blocks, so older snapshots are pruned to bound storage.
const CHECKPOINT_RETENTION: i64 = 64;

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
        subject: &AccountingSubject,
    ) -> Result<Vec<PositionAccount>, StoreError> {
        let rows = self.run(
            sqlx::query(
                "SELECT account FROM position_accounts \
                 WHERE chain_id = $1 AND subject_address = $2",
            )
            .bind(subject.chain_id as i64)
            .bind(format!("{:#x}", subject.address))
            .fetch_all(&self.pool),
        )?;
        rows.into_iter()
            .map(|row| {
                let value: serde_json::Value = row
                    .try_get("account")
                    .map_err(|err| StoreError::Backend(format!("read position account: {err}")))?;
                serde_json::from_value(value)
                    .map_err(|err| StoreError::Backend(format!("decode position account: {err}")))
            })
            .collect()
    }

    fn upsert_position_account(&mut self, account: PositionAccount) -> Result<(), StoreError> {
        let subject = account.subject.clone();
        let value = serde_json::to_value(&account)
            .map_err(|err| StoreError::Backend(format!("encode position account: {err}")))?;
        self.run(
            sqlx::query(
                r#"
                INSERT INTO position_accounts
                    (chain_id, subject_address, venue, kind, asset, account)
                VALUES ($1, $2, $3, $4, $5, $6)
                ON CONFLICT (chain_id, subject_address, venue, kind, asset) DO UPDATE SET
                    account = EXCLUDED.account,
                    updated_at = now()
                "#,
            )
            .bind(subject.chain_id as i64)
            .bind(format!("{:#x}", subject.address))
            .bind(format!("{:#x}", account.key))
            .bind(format!("{:?}", account.kind))
            .bind(format!("{:#x}", account.asset))
            .bind(value)
            .execute(&self.pool),
        )?;
        Ok(())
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

    fn record_realization_events(&mut self, events: &[RealizationEvent]) -> Result<(), StoreError> {
        let Some(hash) = events
            .first()
            .map(|event| event.disposal_report_hash.clone())
        else {
            return Ok(());
        };
        // Re-applying a report replaces its events instead of duplicating.
        self.run(
            sqlx::query(
                "DELETE FROM realization_events WHERE chain_id = $1 AND disposal_report_hash = $2",
            )
            .bind(self.subject.chain_id as i64)
            .bind(&hash)
            .execute(&self.pool),
        )?;
        for event in events {
            let value = serde_json::to_value(event)
                .map_err(|err| StoreError::Backend(format!("encode realization event: {err}")))?;
            self.run(
                sqlx::query(
                    r#"
                    INSERT INTO realization_events (
                        chain_id, subject_address, disposal_report_hash, asset, block_number, event
                    )
                    VALUES ($1, $2, $3, $4, $5, $6)
                    "#,
                )
                .bind(self.subject.chain_id as i64)
                .bind(format!("{:#x}", event.subject))
                .bind(&event.disposal_report_hash)
                .bind(format!("{:#x}", event.asset))
                .bind(event.disposal_block as i64)
                .bind(value)
                .execute(&self.pool),
            )?;
        }
        Ok(())
    }

    fn checkpoint(&mut self, block_number: u64) {
        let Ok(accounts) = self.inventory_accounts(&self.subject.clone()) else {
            return;
        };
        // Positions are snapshotted alongside inventory, not instead of it: a
        // rewind that restored only one side would leave the two describing
        // different blocks.
        let Ok(positions) = self.position_accounts(&self.subject.clone()) else {
            return;
        };
        let Ok(cursor) = self.replay_cursor() else {
            return;
        };
        let (Ok(accounts_json), Ok(positions_json), Ok(cursor_json)) = (
            serde_json::to_value(&accounts),
            serde_json::to_value(&positions),
            serde_json::to_value(&cursor),
        ) else {
            return;
        };
        let subject = format!("{:#x}", self.subject.address);
        let _ = self.run(
            sqlx::query(
                r#"
                INSERT INTO position_checkpoints (
                    policy_id, chain_id, subject_address, block_number, cursor, accounts,
                    positions
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7)
                ON CONFLICT (policy_id, chain_id, subject_address, block_number) DO UPDATE SET
                    cursor = EXCLUDED.cursor,
                    accounts = EXCLUDED.accounts,
                    positions = EXCLUDED.positions,
                    created_at = now()
                "#,
            )
            .bind(&self.policy_id)
            .bind(self.subject.chain_id as i64)
            .bind(&subject)
            .bind(block_number as i64)
            .bind(cursor_json)
            .bind(accounts_json)
            .bind(positions_json)
            .execute(&self.pool),
        );
        // Prune snapshots beyond the retention window.
        let _ = self.run(
            sqlx::query(
                r#"
                DELETE FROM position_checkpoints
                WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3
                  AND block_number NOT IN (
                    SELECT block_number FROM position_checkpoints
                    WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3
                    ORDER BY block_number DESC
                    LIMIT $4
                  )
                "#,
            )
            .bind(&self.policy_id)
            .bind(self.subject.chain_id as i64)
            .bind(&subject)
            .bind(CHECKPOINT_RETENTION)
            .execute(&self.pool),
        );
    }

    fn rewind_to_block(&mut self, block_number: u64) -> Result<Option<ReplayCursor>, StoreError> {
        let subject = format!("{:#x}", self.subject.address);
        let chain_id = self.subject.chain_id as i64;

        let snapshot = self.run(
            sqlx::query(
                r#"
                SELECT block_number, cursor, accounts, positions FROM position_checkpoints
                WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3
                  AND block_number <= $4
                ORDER BY block_number DESC
                LIMIT 1
                "#,
            )
            .bind(&self.policy_id)
            .bind(chain_id)
            .bind(&subject)
            .bind(block_number as i64)
            .fetch_optional(&self.pool),
        )?;

        // Everything after the rewind point is dropped in either branch.
        self.run(
            sqlx::query(
                "DELETE FROM realization_events WHERE chain_id = $1 AND subject_address = $2 AND block_number > $3",
            )
            .bind(chain_id)
            .bind(&subject)
            .bind(block_number as i64)
            .execute(&self.pool),
        )?;
        self.run(
            sqlx::query(
                r#"
                DELETE FROM position_checkpoints
                WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3 AND block_number > $4
                "#,
            )
            .bind(&self.policy_id)
            .bind(chain_id)
            .bind(&subject)
            .bind(block_number as i64)
            .execute(&self.pool),
        )?;
        self.run(
            sqlx::query(
                "DELETE FROM inventory_accounts WHERE chain_id = $1 AND subject_address = $2",
            )
            .bind(chain_id)
            .bind(&subject)
            .execute(&self.pool),
        )?;
        self.run(
            sqlx::query(
                "DELETE FROM position_accounts WHERE chain_id = $1 AND subject_address = $2",
            )
            .bind(chain_id)
            .bind(&subject)
            .execute(&self.pool),
        )?;

        let Some(row) = snapshot else {
            // No checkpoint that old: reset to empty, like the in-memory store.
            self.run(
                sqlx::query(
                    "DELETE FROM replay_cursor WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3",
                )
                .bind(&self.policy_id)
                .bind(chain_id)
                .bind(&subject)
                .execute(&self.pool),
            )?;
            return Ok(None);
        };

        let accounts: Vec<InventoryAccount> = serde_json::from_value(row.get("accounts"))
            .map_err(|err| StoreError::Backend(format!("decode checkpoint accounts: {err}")))?;
        // A checkpoint written before the `positions` column existed decodes as
        // empty, which restores nothing — the same outcome as before the column,
        // and better than restoring balances from the orphaned side.
        let positions: Vec<PositionAccount> = serde_json::from_value(row.get("positions"))
            .map_err(|err| StoreError::Backend(format!("decode checkpoint positions: {err}")))?;
        let cursor: Option<ReplayCursor> = serde_json::from_value(row.get("cursor"))
            .map_err(|err| StoreError::Backend(format!("decode checkpoint cursor: {err}")))?;

        for account in accounts {
            self.upsert_inventory_account(account)?;
        }
        for position in positions {
            self.upsert_position_account(position)?;
        }
        match &cursor {
            Some(cursor) => self.put_replay_cursor(cursor.clone())?,
            None => {
                self.run(
                    sqlx::query(
                        "DELETE FROM replay_cursor WHERE policy_id = $1 AND chain_id = $2 AND subject_address = $3",
                    )
                    .bind(&self.policy_id)
                    .bind(chain_id)
                    .bind(&subject)
                    .execute(&self.pool),
                )?;
            }
        }
        Ok(cursor)
    }
}
