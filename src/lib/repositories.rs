use crate::db::PgPool;
use crate::models::{
    AddressLabel, Block, Chain, EthLabelAccount, KnownAddress, LastProcessedBlock, RuleMetadata, Token, TokenEvent
};
use anyhow::{Ok, Result};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;

pub struct ChainRepository;

impl ChainRepository {
    pub async fn get_or_create(pool: &PgPool, chain_id: i32, name: &str) -> Result<Chain> {
        let chain = sqlx::query_as::<_, Chain>(
            "INSERT INTO chains (chain_id, name) VALUES ($1, $2)
             ON CONFLICT (chain_id) DO UPDATE SET name = EXCLUDED.name
             RETURNING *",
        )
        .bind(chain_id)
        .bind(name)
        .fetch_one(pool)
        .await?;

        Ok(chain)
    }

    pub async fn get_by_chain_id(pool: &PgPool, chain_id: i32) -> Result<Option<Chain>> {
        let chain = sqlx::query_as::<_, Chain>("SELECT * FROM chains WHERE chain_id = $1")
            .bind(chain_id)
            .fetch_optional(pool)
            .await?;

        Ok(chain)
    }
}
pub struct LastProcessedBlockRepository;

impl LastProcessedBlockRepository {
    /// Get the last processed block for a specific (chain, token) pair.
    pub async fn get_last_processed_block(
        pool: &PgPool,
        chain_id: i32,
        token_id: i32,
    ) -> Result<Option<LastProcessedBlock>> {
        let last_processed_block = sqlx::query_as::<_, LastProcessedBlock>(
            r#"
            SELECT *
            FROM last_processed_blocks
            WHERE chain_id = $1 AND token_id = $2
            ORDER BY block_number DESC
            LIMIT 1
            "#,
        )
        .bind(chain_id)
        .bind(token_id)
        .fetch_optional(pool)
        .await?;

        Ok(last_processed_block)
    }

    /// Upsert the last processed block for a specific (chain, token) pair.
    /// This guarantees we always keep the highest processed block and its timestamp.
    pub async fn upsert_last_processed_block(
        pool: &PgPool,
        chain_id: i32,
        token_id: i32,
        block_number: i64,
        timestamp: DateTime<Utc>,
    ) -> Result<LastProcessedBlock> {
        let last_processed_block = sqlx::query_as::<_, LastProcessedBlock>(
            r#"
            INSERT INTO last_processed_blocks (chain_id, token_id, block_number, timestamp)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (chain_id, token_id) DO UPDATE
            SET block_number = EXCLUDED.block_number,
                timestamp    = EXCLUDED.timestamp
            RETURNING *
            "#,
        )
        .bind(chain_id)
        .bind(token_id)
        .bind(block_number)
        .bind(timestamp)
        .fetch_one(pool)
        .await?;

        Ok(last_processed_block)
    }
}

pub struct BlockRepository;

impl BlockRepository {
    pub async fn insert_or_get(
        pool: &PgPool,
        chain_id: i32,
        block_number: i64,
        block_hash: &str,
        timestamp: DateTime<Utc>,
    ) -> Result<Block> {
        let block = sqlx::query_as::<_, Block>(
            "INSERT INTO blocks (chain_id, block_number, block_hash, timestamp)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (chain_id, block_number) DO UPDATE SET block_hash = EXCLUDED.block_hash
             RETURNING *",
        )
        .bind(chain_id)
        .bind(block_number)
        .bind(block_hash)
        .bind(timestamp)
        .fetch_one(pool)
        .await?;

        Ok(block)
    }
    pub async fn get_by_block_number(
        pool: &PgPool,
        chain_id: i32,
        block_number: i64,
    ) -> Result<Option<Block>> {
        let block = sqlx::query_as::<_, Block>(
            "SELECT * FROM blocks WHERE chain_id = $1 AND block_number = $2",
        )
        .bind(chain_id)
        .bind(block_number)
        .fetch_optional(pool)
        .await?;
        Ok(block)
    }
}

pub struct TokenRepository;

impl TokenRepository {
    pub async fn get_or_create(
        pool: &PgPool,
        chain_id: i32,
        token_address: &str,
        symbol: Option<&str>,
        decimals: Option<i32>,
        name: Option<&str>,
    ) -> Result<Token> {
        let token = sqlx::query_as::<_, Token>(
            "INSERT INTO tokens (chain_id, token_address, symbol, decimals, name)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (chain_id, token_address) DO UPDATE
             SET symbol = COALESCE(EXCLUDED.symbol, tokens.symbol),
                 decimals = COALESCE(EXCLUDED.decimals, tokens.decimals),
                 name = COALESCE(EXCLUDED.name, tokens.name)
             RETURNING *",
        )
        .bind(chain_id)
        .bind(token_address)
        .bind(symbol)
        .bind(decimals)
        .bind(name)
        .fetch_one(pool)
        .await?;

        Ok(token)
    }
}

pub struct TokenEventRepository;

impl TokenEventRepository {
    pub async fn insert(
        pool: &PgPool,
        block_id: i32,
        token_id: i32,
        transaction_hash: &str,
        log_index: i32,
        from_address: Option<&str>,
        to_address: Option<&str>,
        amount: Decimal,
        timestamp: DateTime<Utc>,
        event_type: &str,
    ) -> Result<TokenEvent> {
        let event = sqlx::query_as::<_, TokenEvent>(
            "INSERT INTO token_events 
             (block_id, token_id, transaction_hash, log_index, from_address, to_address, amount, timestamp, event_type)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (block_id, transaction_hash, log_index) DO NOTHING
             RETURNING *"
        )
        .bind(block_id)
        .bind(token_id)
        .bind(transaction_hash)
        .bind(log_index)
        .bind(from_address)
        .bind(to_address)
        .bind(amount)
        .bind(timestamp)
        .bind(event_type)
        .fetch_optional(pool)
        .await?;

        if event.is_none() {
            let existing = sqlx::query_as::<_, TokenEvent>(
                "SELECT * FROM token_events 
                 WHERE block_id = $1 AND transaction_hash = $2 AND log_index = $3",
            )
            .bind(block_id)
            .bind(transaction_hash)
            .bind(log_index)
            .fetch_one(pool)
            .await?;

            Ok(existing)
        } else {
            Ok(event.unwrap())
        }
    }

    pub async fn get_by_token_id(pool: &PgPool, token_id: i32) -> Result<Vec<TokenEvent>> {
        let events = sqlx::query_as::<_, TokenEvent>(
            "SELECT * FROM token_events WHERE token_id = $1 ORDER BY timestamp DESC",
        )
        .bind(token_id)
        .fetch_all(pool)
        .await?;

        Ok(events)
    }
}

pub struct KnownAddressRepository;

impl KnownAddressRepository {
    fn parse_address(addr: &str) -> anyhow::Result<[u8; 20]> {
        let addr = addr.trim_start_matches("0x");
        let bytes = hex::decode(addr)?;
        if bytes.len() != 20 {
            anyhow::bail!("invalid address length");
        }
        let mut out = [0u8; 20];
        out.copy_from_slice(&bytes);
        Ok(out)
    }
    
    pub async fn ingest(pool: &PgPool, chain_id: u64) -> anyhow::Result<()> {
        let url = format!(
            "https://eth-labels-production.up.railway.app/accounts?chainId={}",
            chain_id
        );
        let rows: Vec<EthLabelAccount> = reqwest::get(&url).await?.json().await?;

        let mut tx = pool.begin().await?;

        for row in rows {
            let address_bytes = Self::parse_address(&row.address)?;
            sqlx::query(
                r#"
                INSERT INTO address_labels (chain_id, address, label, name_tag, source)
                VALUES ($1, $2, $3, $4, 'railway')
                ON CONFLICT (chain_id, address)
                DO UPDATE SET
                  label = EXCLUDED.label,
                  name_tag = EXCLUDED.name_tag,
                  updated_at = now()
                "#,
            )
            .bind(row.chain_id)
            .bind(&address_bytes[..])
            .bind(&row.label)
            .bind(row.name_tag.as_deref())
            .execute(&mut *tx)
            .await?;
            println!(
                "Saved label {:?} | address {} | name_tag {:?}",
                row.label,
                row.address,
                row.name_tag.as_deref()
            );
        }

        tx.commit().await?;
        Ok(())
    }

    pub async fn get_by_chain_and_address(
        pool: &PgPool,
        chain_id: i32,
        address: &str,
    ) -> Result<Option<AddressLabel>> {
        let normalized = address.trim_start_matches("0x").to_lowercase();
        let address_bytes = Self::parse_address(normalized.as_str())?;
        let row = sqlx::query_as::<_, AddressLabel>(
            r#"
            SELECT chain_id, address, label, name_tag, source, created_at, updated_at
            FROM address_labels
            WHERE chain_id = $1 AND address = $2
            "#,
        )
        .bind(chain_id as i64)
        .bind(&address_bytes[..])
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn insert(
        pool: &PgPool,
        chain_id: i32,
        address: &str,
        label: &str,
        name_tag: Option<&str>,
    ) -> Result<AddressLabel> {
        let normalized = address.trim_start_matches("0x").to_lowercase();
        let address_bytes = Self::parse_address(normalized.as_str())?;
        let row = sqlx::query_as::<_, AddressLabel>(
            r#"
            INSERT INTO address_labels (chain_id, address, label, name_tag, source)
            VALUES ($1, $2, $3, $4, 'manual')
            ON CONFLICT (chain_id, address)
            DO UPDATE SET label = EXCLUDED.label, name_tag = EXCLUDED.name_tag, updated_at = now()
            RETURNING chain_id, address, label, name_tag, source, created_at, updated_at
            "#,
        )
        .bind(chain_id as i64)
        .bind(&address_bytes[..])
        .bind(label)
        .bind(name_tag)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }
}

pub struct RuleMetadataRepository;

impl RuleMetadataRepository {
    pub async fn list_enabled(pool: &PgPool) -> Result<Vec<RuleMetadata>> {
        let rows = sqlx::query_as::<_, RuleMetadata>(
            "SELECT * FROM rule_metadata WHERE enabled = true ORDER BY rule_id, version",
        )
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }
}