//! Token-bucket rate limiting keyed by the direct peer address.
//!
//! PRD section 14 requires rate limits and section 7.4 lists them among the
//! server's protections. Each client key gets a bucket of `burst` tokens that
//! refills at `rps` tokens per second; a request spends one token, and a
//! request with less than one token left is rejected with `429` and a
//! `Retry-After` hint (see [`crate::routes`]).
//!
//! The key is the direct peer address from `ConnectInfo`, never a forwarded
//! header (which a client controls), and it is never logged. The bucket map is
//! bounded: idle buckets are dropped when it fills up.

use std::collections::HashMap;
use std::env;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Default requests per second, per client.
pub const DEFAULT_RPS: f64 = 20.0;

/// Default burst size, per client.
pub const DEFAULT_BURST: u32 = 40;

/// Environment variable overriding [`DEFAULT_RPS`].
pub const RPS_ENV: &str = "BROWS_PRIV_RATE_LIMIT_RPS";

/// Environment variable overriding [`DEFAULT_BURST`].
pub const BURST_ENV: &str = "BROWS_PRIV_RATE_LIMIT_BURST";

/// Maximum number of tracked client buckets before idle ones are dropped.
const MAX_BUCKETS: usize = 4096;

/// A bucket untouched for this long is considered idle when the map is full.
const IDLE_TTL: Duration = Duration::from_secs(60);

/// Outcome of one rate-limit check.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateDecision {
    /// A token was available and has been spent.
    Allowed,
    /// No token was available; the request should be rejected.
    Limited {
        /// Seconds to wait before retrying, at least 1.
        retry_after: f64,
    },
}

/// One client's token bucket.
struct Bucket {
    /// Tokens left, refilled continuously at the configured rate.
    tokens: f64,
    /// Last time the bucket was refilled.
    last: Instant,
}

/// Token-bucket limiter shared by every request of one server instance.
pub struct RateLimiter {
    /// Tokens added per second.
    rps: f64,
    /// Maximum tokens per bucket (the burst).
    burst: u32,
    /// One bucket per client key.
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
}

impl RateLimiter {
    /// Builds a limiter with the given rate and burst.
    ///
    /// Non-finite or non-positive rates fall back to [`DEFAULT_RPS`], and a
    /// zero burst is raised to 1, so a bad value degrades safely instead of
    /// disabling the limit or dividing by zero.
    #[must_use]
    pub fn new(rps: f64, burst: u32) -> Self {
        let rps = if rps.is_finite() && rps > 0.0 {
            rps
        } else {
            DEFAULT_RPS
        };
        Self {
            rps,
            burst: burst.max(1),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Builds a limiter from [`RPS_ENV`] and [`BURST_ENV`], with defaults.
    #[must_use]
    pub fn from_env() -> Self {
        let rps = env::var(RPS_ENV)
            .ok()
            .and_then(|value| parse_rps(&value))
            .unwrap_or(DEFAULT_RPS);
        let burst = env::var(BURST_ENV)
            .ok()
            .and_then(|value| parse_burst(&value))
            .unwrap_or(DEFAULT_BURST);
        Self::new(rps, burst)
    }

    /// Configured refill rate in tokens per second.
    #[must_use]
    pub fn rps(&self) -> f64 {
        self.rps
    }

    /// Configured burst size.
    #[must_use]
    pub fn burst(&self) -> u32 {
        self.burst
    }

    /// Checks one request from `key` against the bucket at the current time.
    pub fn check(&self, key: IpAddr) -> RateDecision {
        self.check_at(key, Instant::now())
    }

    /// Checks one request from `key` at `now`.
    ///
    /// `now` is a parameter so tests can exercise refill deterministically.
    pub fn check_at(&self, key: IpAddr, now: Instant) -> RateDecision {
        let burst = f64::from(self.burst);
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if buckets.len() >= MAX_BUCKETS && !buckets.contains_key(&key) {
            buckets.retain(|_, bucket| now.saturating_duration_since(bucket.last) < IDLE_TTL);
            if buckets.len() >= MAX_BUCKETS {
                // Still full: reset. Worst case every client gets a fresh burst.
                buckets.clear();
            }
        }

        let bucket = buckets.entry(key).or_insert(Bucket {
            tokens: burst,
            last: now,
        });
        let elapsed = now.saturating_duration_since(bucket.last);
        bucket.tokens = (bucket.tokens + elapsed.as_secs_f64() * self.rps).min(burst);
        bucket.last = now;

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            RateDecision::Allowed
        } else {
            RateDecision::Limited {
                retry_after: ((1.0 - bucket.tokens) / self.rps).max(1.0),
            }
        }
    }
}

/// Parses [`RPS_ENV`]: a finite positive number.
fn parse_rps(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|rps| rps.is_finite() && *rps > 0.0)
}

/// Parses [`BURST_ENV`]: a positive integer.
fn parse_burst(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok().filter(|burst| *burst > 0)
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;
    use std::time::{Duration, Instant};

    use super::{RateDecision, RateLimiter, parse_burst, parse_rps};

    fn key(last: u8) -> IpAddr {
        IpAddr::from([127, 0, 0, last])
    }

    #[test]
    fn allows_the_burst_then_limits_and_refills() {
        let limiter = RateLimiter::new(10.0, 2);
        let start = Instant::now();

        assert_eq!(limiter.check_at(key(1), start), RateDecision::Allowed);
        assert_eq!(limiter.check_at(key(1), start), RateDecision::Allowed);
        let decision = limiter.check_at(key(1), start);
        let RateDecision::Limited { retry_after } = decision else {
            panic!("third request should be limited, got {decision:?}");
        };
        assert!(retry_after >= 1.0, "{retry_after}");

        // 100 ms at 10 tokens/s refills exactly one token.
        assert_eq!(
            limiter.check_at(key(1), start + Duration::from_millis(100)),
            RateDecision::Allowed
        );
        assert!(matches!(
            limiter.check_at(key(1), start + Duration::from_millis(100)),
            RateDecision::Limited { .. }
        ));
    }

    #[test]
    fn buckets_are_per_client_and_capped_at_the_burst() {
        let limiter = RateLimiter::new(1.0, 1);
        let start = Instant::now();
        assert_eq!(limiter.check_at(key(1), start), RateDecision::Allowed);
        assert!(matches!(
            limiter.check_at(key(1), start),
            RateDecision::Limited { .. }
        ));
        // A different peer has its own bucket.
        assert_eq!(limiter.check_at(key(2), start), RateDecision::Allowed);

        // A long idle period refills to the burst but never beyond it.
        let later = start + Duration::from_secs(3600);
        assert_eq!(limiter.check_at(key(1), later), RateDecision::Allowed);
        assert!(matches!(
            limiter.check_at(key(1), later),
            RateDecision::Limited { .. }
        ));
    }

    #[test]
    fn bad_configuration_degrades_to_defaults() {
        assert!((RateLimiter::new(f64::NAN, 0).rps() - super::DEFAULT_RPS).abs() < f64::EPSILON);
        assert_eq!(RateLimiter::new(0.0, 0).burst(), 1);
        assert!((RateLimiter::new(-3.0, 5).rps() - super::DEFAULT_RPS).abs() < f64::EPSILON);
        assert!(matches!(parse_rps("12.5"), Some(rps) if (rps - 12.5).abs() < f64::EPSILON));
        assert_eq!(parse_rps("0"), None);
        assert_eq!(parse_rps("nan"), None);
        assert_eq!(parse_rps("fast"), None);
        assert_eq!(parse_burst("7"), Some(7));
        assert_eq!(parse_burst("0"), None);
        assert_eq!(parse_burst("x"), None);
    }
}
