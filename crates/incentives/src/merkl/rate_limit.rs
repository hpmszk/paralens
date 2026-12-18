//! Token-bucket limiter for the Merkl API.
//!
//! Anonymous requests are capped at 10/s. Exceeding it earns 429s, and a
//! half-fetched reward set is worse than a slow one — truncation silently
//! inflates every share (see [`crate::refusal::RefusalReason::RewardSetIncomplete`]).

use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// Requests per second permitted to an anonymous caller.
pub const ANONYMOUS_RPS: u32 = 10;

/// A simple token bucket. Cheap, fair enough for a single-process crawler, and
/// deliberately not clever: correctness here is "never exceed the limit", not
/// "extract maximum throughput".
#[derive(Debug)]
pub struct RateLimiter {
    state: Mutex<BucketState>,
    capacity: f64,
    refill_per_second: f64,
}

#[derive(Debug)]
struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

impl RateLimiter {
    #[must_use]
    pub fn per_second(rps: u32) -> Self {
        let capacity = f64::from(rps.max(1));
        Self {
            state: Mutex::new(BucketState {
                tokens: capacity,
                last_refill: Instant::now(),
            }),
            capacity,
            refill_per_second: capacity,
        }
    }

    #[must_use]
    pub fn anonymous() -> Self {
        Self::per_second(ANONYMOUS_RPS)
    }

    /// Block until a request may proceed.
    pub async fn acquire(&self) {
        loop {
            let wait = {
                let mut state = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(state.last_refill).as_secs_f64();
                state.tokens = (state.tokens + elapsed * self.refill_per_second).min(self.capacity);
                state.last_refill = now;

                if state.tokens >= 1.0 {
                    state.tokens -= 1.0;
                    return;
                }
                let deficit = 1.0 - state.tokens;
                Duration::from_secs_f64(deficit / self.refill_per_second)
            };
            tokio::time::sleep(wait).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn bursts_up_to_capacity_then_throttles() {
        let limiter = RateLimiter::per_second(10);
        let start = Instant::now();
        // The initial bucket is full, so the first 10 are immediate.
        for _ in 0..10 {
            limiter.acquire().await;
        }
        assert_eq!(start.elapsed(), Duration::ZERO);
        // The 11th must wait for a refill.
        limiter.acquire().await;
        assert!(
            start.elapsed() >= Duration::from_millis(99),
            "{:?}",
            start.elapsed()
        );
    }
}
