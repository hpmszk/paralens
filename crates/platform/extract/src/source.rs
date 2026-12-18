//! The source abstraction.

use std::future::Future;
use std::time::Duration;

use alloy_primitives::B256;
use async_trait::async_trait;
use paralens_facts::{BlockRange, Coverage, FactBatch, Table};

/// The chain heads a source reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heads {
    pub latest: u64,
    pub finalized: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// Network failure or a temporarily missing block: worth retrying.
    #[error("transport: {0}")]
    Transport(String),
    /// The endpoint asked us to slow down (HTTP 429): retried with a longer
    /// backoff, honouring `Retry-After` when the endpoint sends one.
    #[error("rate limited: {message}")]
    RateLimited {
        message: String,
        retry_after: Option<Duration>,
    },
    /// Data changed between calls (a reorg raced the fetch): worth retrying.
    #[error("inconsistent: {0}")]
    Inconsistent(String),
    /// The source cannot do this at all (for example, no tracing).
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// The source returned something malformed, or for the wrong chain.
    #[error("invalid: {0}")]
    Invalid(String),
}

impl SourceError {
    #[must_use]
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            SourceError::Transport(_)
                | SourceError::Inconsistent(_)
                | SourceError::RateLimited { .. }
        )
    }
}

/// A place chain data comes from.
#[async_trait]
pub trait Source: Send + Sync {
    /// Short name recorded in manifests, for example `rpc` or `hypersync`.
    fn name(&self) -> String;

    /// Tables this source fills completely.
    fn tables(&self) -> Vec<Table>;

    fn coverage(&self) -> Coverage;

    /// The chain id the source itself reports.
    async fn chain_id(&self) -> Result<u64, SourceError>;

    async fn heads(&self) -> Result<Heads, SourceError>;

    /// The canonical hash of one block, or `None` if the source does not have it yet.
    async fn block_hash(&self, number: u64) -> Result<Option<B256>, SourceError>;

    /// Every fact in `range`, normalized. The batch lists the tables it fills.
    async fn fetch(&self, range: BlockRange) -> Result<FactBatch, SourceError>;
}

/// Refuse a source that reports a different chain than the one declared (I10).
///
/// # Errors
/// Returns [`SourceError::Invalid`] on a mismatch.
pub async fn check_chain(source: &dyn Source, declared: u64) -> Result<(), SourceError> {
    let reported = source.chain_id().await?;
    paralens_verify::chain::check_reported_chain(declared, reported)
        .map_err(|e| SourceError::Invalid(e.to_string()))
}

/// Run `f` up to `attempts` times, backing off exponentially from `base`,
/// while it fails with a retryable error.
///
/// # Errors
/// Returns the last error.
/// The shortest wait after a rate limit, doubled per attempt.
pub const RATE_LIMIT_MIN_WAIT: Duration = Duration::from_secs(1);
/// The longest single wait after a rate limit.
pub const RATE_LIMIT_MAX_WAIT: Duration = Duration::from_secs(60);

pub async fn with_retry<T, F, Fut>(
    attempts: u32,
    base: Duration,
    mut f: F,
) -> Result<T, SourceError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, SourceError>>,
{
    let mut attempt = 0;
    loop {
        match f().await {
            Ok(v) => return Ok(v),
            Err(e) if e.retryable() && attempt + 1 < attempts => {
                let backoff = base * 2u32.saturating_pow(attempt);
                let wait = match &e {
                    SourceError::RateLimited { retry_after, .. } => retry_after
                        .unwrap_or(backoff)
                        .max(RATE_LIMIT_MIN_WAIT * 2u32.saturating_pow(attempt))
                        .min(RATE_LIMIT_MAX_WAIT),
                    _ => backoff,
                };
                tracing::warn!(error = %e, attempt, wait_ms = wait.as_millis() as u64, "retrying source call");
                tokio::time::sleep(wait).await;
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test(start_paused = true)]
    async fn rate_limits_back_off_longer_and_honour_retry_after() {
        let calls = AtomicU32::new(0);
        let started = tokio::time::Instant::now();
        let out = with_retry(3, Duration::from_millis(1), || {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    Err(SourceError::RateLimited {
                        message: "429".into(),
                        retry_after: Some(Duration::from_secs(5)),
                    })
                } else if n == 1 {
                    Err(SourceError::RateLimited {
                        message: "429".into(),
                        retry_after: None,
                    })
                } else {
                    Ok(n)
                }
            }
        })
        .await;
        assert_eq!(out.unwrap(), 2);
        // 5 s (Retry-After) then 2 s (the floor doubled), not 1 ms + 2 ms.
        assert_eq!(started.elapsed(), Duration::from_secs(7));
    }

    #[tokio::test]
    async fn retries_transient_errors_only() {
        let calls = AtomicU32::new(0);
        let out = with_retry(5, Duration::from_millis(1), || {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            async move {
                if n < 2 {
                    Err(SourceError::Transport("flaky".into()))
                } else {
                    Ok(n)
                }
            }
        })
        .await;
        assert_eq!(out, Ok(2));

        let calls = AtomicU32::new(0);
        let out: Result<(), _> = with_retry(5, Duration::from_millis(1), || {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Err(SourceError::Invalid("bad".into())) }
        })
        .await;
        assert!(out.is_err());
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "invalid data is not retried"
        );
    }
}
