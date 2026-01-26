mod config;
mod pool;

pub use config::DbConfig;
pub use pool::Database;
pub use sqlx::PgPool;

pub mod prelude {
    pub use super::{Database, DbConfig, PgPool};
    pub use super::create_pool;
}

use anyhow::Result;
use sqlx::PgPool as SqlxPool;

pub async fn create_pool(config: Option<DbConfig>) -> Result<SqlxPool> {
    let config = config.unwrap_or_default();
    pool::create_pool_internal(config).await
}
