use anyhow::Result;
use sqlx::{PgPool, postgres::PgPoolOptions};
use super::DbConfig;

/// Main database connection manager
/// 
/// This struct wraps the connection pool and provides convenient methods
/// for database operations.
/// 
/// # Example
/// ```no_run
/// use envio_rs::db::Database;
/// 
/// # async fn example() -> anyhow::Result<()> {
/// let db = Database::new(None).await?;
/// db.migrate().await?;
/// db.health_check().await?;
/// 
/// // Use the pool directly
/// let pool = db.pool();
/// sqlx::query("SELECT 1").execute(pool).await?;
/// # Ok(())
/// # }
/// ```
pub struct Database {
    pool: PgPool,
}

impl Database {
    /// Create a new database connection with the given configuration
    /// 
    /// If `config` is `None`, it will use environment variables or defaults.
    pub async fn new(config: Option<DbConfig>) -> Result<Self> {
        let pool = create_pool_internal(config.unwrap_or_default()).await?;
        Ok(Self { pool })
    }

    /// Get a reference to the underlying connection pool
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Get ownership of the connection pool (useful for moving to other contexts)
    pub fn into_pool(self) -> PgPool {
        self.pool
    }

}

/// Internal function to create a pool (used by both Database and create_pool)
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
