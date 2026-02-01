//! API key auth and rate limit middleware.

use axum::{extract::Request, http::StatusCode, middleware::Next, response::Response};
use redis::AsyncCommands;

const X_API_KEY: &str = "x-api-key";

/// API key from env (PARALENS_API_KEY). If unset, no auth required (dev).
pub fn api_key_from_env() -> Option<String> {
    std::env::var("PARALENS_API_KEY").ok()
}

/// Middleware: require X-API-Key header to match PARALENS_API_KEY when set.
pub async fn require_api_key(request: Request, next: Next) -> Result<Response, StatusCode> {
    let key = api_key_from_env();
    if let Some(ref expected) = key {
        let provided = request
            .headers()
            .get(X_API_KEY)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if provided != expected.as_str() {
            return Err(StatusCode::UNAUTHORIZED);
        }
    }
    Ok(next.run(request).await)
}

/// Rate limit: Redis key ratelimit:apikey:{key}:60, increment, TTL 60s, reject if > limit.
pub async fn rate_limit_middleware(request: Request, next: Next) -> Result<Response, StatusCode> {
    let redis_url = std::env::var("REDIS_URL").ok();
    let limit: u32 = std::env::var("RATE_LIMIT_PER_MINUTE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    let api_key = request
        .headers()
        .get(X_API_KEY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("anonymous");
    if let Some(ref url) = redis_url {
        if let Ok(client) = redis::Client::open(url.as_str()) {
            if let Ok(mut conn) = client.get_multiplexed_async_connection().await {
                let key = format!("ratelimit:apikey:{}:60", api_key);
                let count: u32 = conn.incr(&key, 1).await.unwrap_or(0);
                if count == 1 {
                    let _: Result<(), _> = conn.expire(&key, 60).await;
                }
                if count > limit {
                    return Err(StatusCode::TOO_MANY_REQUESTS);
                }
            }
        }
    }
    Ok(next.run(request).await)
}
