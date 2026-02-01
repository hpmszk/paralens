use crate::db::PgPool;
use crate::models::{
    Block, Chain, KnownAddress, LastProcessedBlock, RuleMetadata, Token, TokenEvent,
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
    pub async fn get_by_chain_and_address(
        pool: &PgPool,
        chain_id: i32,
        address: &str,
    ) -> Result<Option<KnownAddress>> {
        let addr_lower = address.to_lowercase();
        let row = sqlx::query_as::<_, KnownAddress>(
            "SELECT * FROM known_addresses WHERE chain_id = $1 AND LOWER(address) = $2",
        )
        .bind(chain_id)
        .bind(&addr_lower)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn insert(
        pool: &PgPool,
        chain_id: i32,
        address: &str,
        label: Option<&str>,
        category: &str,
    ) -> Result<KnownAddress> {
        let addr_lower = address.to_lowercase();
        let row = sqlx::query_as::<_, KnownAddress>(
            "INSERT INTO known_addresses (chain_id, address, label, category)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (chain_id, address) DO UPDATE SET label = COALESCE(EXCLUDED.label, known_addresses.label), category = EXCLUDED.category
             RETURNING *",
        )
        .bind(chain_id)
        .bind(&addr_lower)
        .bind(label)
        .bind(category)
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
