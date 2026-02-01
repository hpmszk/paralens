//! Known address registry: PostgreSQL (canonical) + Redis (hot lookup) (Purpose §10).

use crate::db::PgPool;
use crate::repositories::KnownAddressRepository;
use anyhow::Result;
use redis::AsyncCommands;

const CACHE_TTL_SECS: u64 = 300;
const KEY_PREFIX: &str = "known";

fn cache_key(chain_id: i32, address: &str) -> String {
    let addr = address.to_lowercase();
    format!("{}:{}:{}", KEY_PREFIX, chain_id, addr)
}

/// Known address registry with Redis cache and Postgres backend.
pub struct KnownAddressRegistry {
    pool: PgPool,
    redis_url: Option<String>,
}

impl KnownAddressRegistry {
    pub fn new(pool: PgPool, redis_url: Option<String>) -> Self {
        Self { pool, redis_url }
    }

    /// Return true if the address is in the known registry for the given chain.
    pub async fn is_known(&self, chain_id: i32, address: &str) -> Result<bool> {
        let addr_lower = address.to_lowercase();
        if let Some(ref url) = self.redis_url {
            if let Ok(client) = redis::Client::open(url.as_str()) {
                if let Ok(mut conn) = client.get_multiplexed_async_connection().await {
                    let key = cache_key(chain_id, &addr_lower);
                    let cached: redis::RedisResult<String> = conn.get(&key).await;
                    if let Ok(v) = cached {
                        return Ok(v == "1");
                    }
                }
            }
        }
        let row =
            KnownAddressRepository::get_by_chain_and_address(&self.pool, chain_id, &addr_lower)
                .await?;
        let known = row.is_some();
        if known {
            if let Some(ref url) = self.redis_url {
                if let Ok(client) = redis::Client::open(url.as_str()) {
                    if let Ok(mut conn) = client.get_multiplexed_async_connection().await {
                        let key = cache_key(chain_id, &addr_lower);
                        let _: Result<(), _> = conn.set_ex(key, "1", CACHE_TTL_SECS).await;
                    }
                }
            }
        }
        Ok(known)
    }
}
