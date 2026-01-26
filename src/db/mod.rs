mod config;
mod pool;


pub use config::DbConfig;
pub use pool::Database;

/// Re-export commonly used types
pub use sqlx::PgPool;

/// Database module prelude - import this for common database operations
pub mod prelude {
    pub use super::{Database, DbConfig, PgPool};
    pub use super::{create_pool};
}

use anyhow::Result;
use sqlx::PgPool as SqlxPool;

/// Create a PostgreSQL connection pool with default configuration
/// 
/// # Example
/// ```no_run
/// use envio_rs::db::create_pool;
/// 
/// # async fn example() -> anyhow::Result<()> {
/// let pool = create_pool(None).await?;
/// # Ok(())
/// # }
/// ```
pub async fn create_pool(config: Option<DbConfig>) -> Result<SqlxPool> {
    let config = config.unwrap_or_default();
    pool::create_pool_internal(config).await
}
