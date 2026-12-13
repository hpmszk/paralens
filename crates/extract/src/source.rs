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
    /// Network, rate limit or a temporarily missing block: worth retrying.
    #[error("transport: {0}")]
    Transport(String),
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
            SourceError::Transport(_) | SourceError::Inconsistent(_)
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
                let wait = base * 2u32.saturating_pow(attempt);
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
