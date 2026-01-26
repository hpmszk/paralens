use anyhow::Result;
use sqlx::{PgPool, postgres::PgPoolOptions};
use super::DbConfig;

pub struct Database {
    pool: PgPool,
}

impl Database {
    pub async fn new(config: Option<DbConfig>) -> Result<Self> {
        let pool = create_pool_internal(config.unwrap_or_default()).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub fn into_pool(self) -> PgPool {
        self.pool
    }
}

pub(super) async fn create_pool_internal(config: DbConfig) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(config.max_connections)
        .min_connections(config.min_connections)
        .acquire_timeout(config.acquire_timeout)
        .idle_timeout(Some(config.idle_timeout))
        .max_lifetime(Some(config.max_lifetime))
        .connect(&config.url)
        .await?;
    
    Ok(pool)
}
