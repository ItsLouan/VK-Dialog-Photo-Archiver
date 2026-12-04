use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

/// Reserves sequential rate-limit slots under a mutex so concurrent tasks never burst past VK limits.
pub struct TokenBucketRateLimiter {
    min_interval: Duration,
    next_allowed: Mutex<Instant>,
}

impl TokenBucketRateLimiter {
    pub fn new(min_interval_ms: u64) -> Self {
        Self {
            min_interval: Duration::from_millis(min_interval_ms),
            next_allowed: Mutex::new(Instant::now()),
        }
    }

    pub async fn acquire(&self) {
        let sleep_until = {
            let mut next = self.next_allowed.lock().await;
            let now = Instant::now();
            let scheduled = if *next > now { *next } else { now };
            *next = scheduled + self.min_interval;
            scheduled
        };
        tokio::time::sleep_until(sleep_until).await;
    }
}
