//! Small in-memory token-bucket rate limiter, keyed by (bucket name, caller).
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

pub struct RateLimiter {
    buckets: Mutex<HashMap<(&'static str, String), (f64, Instant)>>,
    /// Multiplies every limit (tests and trusted deployments raise it).
    scale: f64,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl RateLimiter {
    pub fn new(scale: f64) -> Self {
        Self { buckets: Mutex::new(HashMap::new()), scale: scale.max(0.01) }
    }

    /// `burst` requests at once, refilling at `per_sec`. Err(ms to wait) when empty.
    pub fn check(&self, bucket: &'static str, key: &str, burst: f64, per_sec: f64) -> Result<(), u64> {
        let (burst, per_sec) = (burst * self.scale, per_sec * self.scale);
        let mut map = self.buckets.lock().unwrap();
        if map.len() > 100_000 {
            let now = Instant::now();
            map.retain(|_, (_, t)| now.duration_since(*t).as_secs() < 600);
        }
        let now = Instant::now();
        let entry = map.entry((bucket, key.to_string())).or_insert((burst, now));
        let elapsed = now.duration_since(entry.1).as_secs_f64();
        entry.0 = (entry.0 + elapsed * per_sec).min(burst);
        entry.1 = now;
        if entry.0 >= 1.0 {
            entry.0 -= 1.0;
            Ok(())
        } else {
            Err((((1.0 - entry.0) / per_sec) * 1000.0).ceil() as u64)
        }
    }
}
