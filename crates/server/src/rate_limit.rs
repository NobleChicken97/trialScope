//! Token-bucket rate limiting keyed by client address.
//!
//! PRD section 14 requires rate limits and section 7.4 lists them among the
//! server's protections. Each client key gets a bucket of `burst` tokens that
//! refills at `rps` tokens per second; a request spends one token, and a
//! request with less than one token left is rejected with `429` and a
//! `Retry-After` hint (see [`crate::routes`]).
//!
//! By default the key is the direct peer address from `ConnectInfo`. A
//! deployment behind a CDN that sets `CloudFront-Viewer-Address` can opt in to
//! trusted-proxy mode with [`TRUSTED_PROXY_ENV`]: the key then becomes the
//! viewer IP from that header (`ip`, `ip:port` or `[ipv6]:port`), falling back
//! to the peer address when the header is absent or malformed. Because the
//! peer behind `CloudFront` is the edge address, default mode would otherwise
//! share one bucket across every viewer of that edge.
//!
//! `X-Forwarded-For` is a client-controlled header and is never consulted in
//! either mode. The key is never logged. The bucket map is bounded: idle
//! buckets are dropped when it fills up.

use std::collections::HashMap;
use std::env;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

/// Default requests per second, per client.
pub const DEFAULT_RPS: f64 = 20.0;

/// Default burst size, per client.
pub const DEFAULT_BURST: u32 = 40;

/// Environment variable overriding [`DEFAULT_RPS`].
pub const RPS_ENV: &str = "BROWS_PRIV_RATE_LIMIT_RPS";

/// Environment variable overriding [`DEFAULT_BURST`].
pub const BURST_ENV: &str = "BROWS_PRIV_RATE_LIMIT_BURST";

/// Environment variable enabling trusted-proxy keying (`1`/`on`/`true`/`yes`;
/// any other value or unset keeps the default direct-peer key).
///
/// Enable this ONLY when the server is reachable exclusively through a CDN
/// that sets `CloudFront-Viewer-Address` (`CloudFront` overwrites the header
/// with the viewer `ip:port`). On a directly reachable server a client can
/// send the header itself and pick its own bucket.
pub const TRUSTED_PROXY_ENV: &str = "BROWS_PRIV_TRUSTED_PROXY";

/// Header carrying the viewer address, set by `CloudFront` (never a client
/// header when requests only arrive through `CloudFront`).
pub const VIEWER_ADDRESS_HEADER: &str = "cloudfront-viewer-address";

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
    /// Key buckets by the viewer IP in [`VIEWER_ADDRESS_HEADER`] instead of
    /// the direct peer address. Off by default.
    trusted_proxy: bool,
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
            trusted_proxy: false,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Enables (or disables) trusted-proxy keying; off unless enabled here or
    /// via [`TRUSTED_PROXY_ENV`] in [`RateLimiter::from_env`].
    #[must_use]
    pub fn with_trusted_proxy(mut self, trusted_proxy: bool) -> Self {
        self.trusted_proxy = trusted_proxy;
        self
    }

    /// Builds a limiter from [`RPS_ENV`], [`BURST_ENV`] and
    /// [`TRUSTED_PROXY_ENV`], with defaults.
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
        let trusted_proxy =
            env::var(TRUSTED_PROXY_ENV).is_ok_and(|value| parse_trusted_proxy(&value));
        Self::new(rps, burst).with_trusted_proxy(trusted_proxy)
    }

    /// Whether trusted-proxy keying is enabled.
    #[must_use]
    pub fn trusted_proxy(&self) -> bool {
        self.trusted_proxy
    }

    /// The bucket key for a request whose direct peer address is `peer` and
    /// whose headers are `headers`.
    ///
    /// Default mode always returns `peer`. In trusted-proxy mode the viewer IP
    /// from [`VIEWER_ADDRESS_HEADER`] is used when the header is present and
    /// parses; otherwise the peer address is used. `X-Forwarded-For` is never
    /// consulted in either mode.
    #[must_use]
    pub fn client_key(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        if self.trusted_proxy
            && let Some(viewer) = viewer_ip(headers)
        {
            return viewer;
        }
        peer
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

/// Parses [`TRUSTED_PROXY_ENV`]: only an explicit truthy value enables it, so
/// a typo degrades to the safe default (off).
fn parse_trusted_proxy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "on" | "true" | "yes"
    )
}

/// The viewer IP from [`VIEWER_ADDRESS_HEADER`], if present and well formed.
fn viewer_ip(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get(VIEWER_ADDRESS_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_viewer_address)
}

/// Parses a `CloudFront-Viewer-Address` value: `ip`, `ip:port` or
/// `[ipv6]:port` (also a bare `[ipv6]`). Returns `None` for anything else.
fn parse_viewer_address(value: &str) -> Option<IpAddr> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Some(rest) = value.strip_prefix('[') {
        let (addr, after) = rest.split_once(']')?;
        if !(after.is_empty() || after.strip_prefix(':').is_some_and(is_port)) {
            return None;
        }
        return addr.parse().ok();
    }
    if let Ok(addr) = value.parse::<IpAddr>() {
        return Some(addr);
    }
    let (addr, port) = value.rsplit_once(':')?;
    if !is_port(port) {
        return None;
    }
    addr.parse().ok()
}

/// Whether `port` is a non-empty run of ASCII digits.
fn is_port(port: &str) -> bool {
    !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use std::time::{Duration, Instant};

    use axum::http::{HeaderMap, HeaderValue};

    use super::{
        RateDecision, RateLimiter, VIEWER_ADDRESS_HEADER, parse_burst, parse_rps,
        parse_trusted_proxy, parse_viewer_address,
    };

    fn key(last: u8) -> IpAddr {
        IpAddr::from([127, 0, 0, last])
    }

    fn ipv4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(a, b, c, d))
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                axum::http::HeaderName::try_from(*name).expect("header name"),
                HeaderValue::from_str(value).expect("header value"),
            );
        }
        map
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

    #[test]
    fn viewer_address_parses_ipv4_ipv6_and_ports_defensively() {
        assert_eq!(parse_viewer_address("1.2.3.4:5678"), Some(ipv4(1, 2, 3, 4)));
        assert_eq!(
            parse_viewer_address(" 1.2.3.4:5678 "),
            Some(ipv4(1, 2, 3, 4))
        );
        assert_eq!(parse_viewer_address("1.2.3.4"), Some(ipv4(1, 2, 3, 4)));
        assert_eq!(
            parse_viewer_address("[2001:db8::1]:443"),
            Some(IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().expect("v6")))
        );
        assert_eq!(
            parse_viewer_address("2001:db8::1"),
            Some(IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().expect("v6")))
        );
        assert_eq!(parse_viewer_address(""), None);
        assert_eq!(parse_viewer_address("   "), None);
        assert_eq!(parse_viewer_address("not-an-ip:80"), None);
        assert_eq!(parse_viewer_address("1.2.3.4:"), None);
        assert_eq!(parse_viewer_address("1.2.3.4:abc"), None);
        assert_eq!(parse_viewer_address("[2001:db8::1"), None);
        assert_eq!(parse_viewer_address("[2001:db8::1]x"), None);
        assert_eq!(parse_viewer_address("[2001:db8::1]:port"), None);
        assert_eq!(parse_viewer_address("[not-ip]:443"), None);
        assert_eq!(
            parse_viewer_address("::1"),
            Some(IpAddr::V6(Ipv6Addr::LOCALHOST))
        );
        // Trailing junk after an IPv4 address is rejected.
        assert_eq!(parse_viewer_address("1.2.3.4:80:90"), None);
    }

    #[test]
    fn trusted_proxy_flag_only_accepts_explicit_truthy_values() {
        for truthy in ["1", "on", "ON", "true", " True ", "yes"] {
            assert!(parse_trusted_proxy(truthy), "{truthy:?}");
        }
        for falsy in ["", "0", "off", "false", "no", "maybe", "enabled "] {
            assert!(!parse_trusted_proxy(falsy), "{falsy:?}");
        }
    }

    #[test]
    fn client_key_uses_peer_by_default_and_ignores_viewer_and_forwarded_headers() {
        let limiter = RateLimiter::new(1.0, 1);
        assert!(!limiter.trusted_proxy());
        let peer = ipv4(203, 0, 113, 9);
        let map = headers(&[
            (VIEWER_ADDRESS_HEADER, "1.2.3.4:5678"),
            ("x-forwarded-for", "5.6.7.8"),
        ]);
        assert_eq!(limiter.client_key(peer, &map), peer);
        assert_eq!(limiter.client_key(peer, &headers(&[])), peer);
    }

    #[test]
    fn client_key_uses_viewer_ip_in_trusted_mode_and_falls_back_to_peer() {
        let limiter = RateLimiter::new(1.0, 1).with_trusted_proxy(true);
        assert!(limiter.trusted_proxy());
        let peer = ipv4(203, 0, 113, 9);

        assert_eq!(
            limiter.client_key(peer, &headers(&[(VIEWER_ADDRESS_HEADER, "1.2.3.4:5678")])),
            ipv4(1, 2, 3, 4)
        );
        assert_eq!(
            limiter.client_key(
                peer,
                &headers(&[(VIEWER_ADDRESS_HEADER, "[2001:db8::1]:443")])
            ),
            IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().expect("v6"))
        );
        // Missing or malformed header falls back to the peer address.
        assert_eq!(limiter.client_key(peer, &headers(&[])), peer);
        assert_eq!(
            limiter.client_key(peer, &headers(&[(VIEWER_ADDRESS_HEADER, "garbage")])),
            peer
        );
        assert_eq!(
            limiter.client_key(peer, &headers(&[(VIEWER_ADDRESS_HEADER, "")])),
            peer
        );
    }

    #[test]
    fn x_forwarded_for_is_never_trusted_in_either_mode() {
        let peer = ipv4(203, 0, 113, 9);
        let map = headers(&[("x-forwarded-for", "5.6.7.8")]);
        let off = RateLimiter::new(1.0, 1);
        let on = RateLimiter::new(1.0, 1).with_trusted_proxy(true);
        assert_eq!(off.client_key(peer, &map), peer);
        assert_eq!(on.client_key(peer, &map), peer);
        // Forwarded alone never changes the key, even beside a valid viewer.
        let both = headers(&[
            ("x-forwarded-for", "5.6.7.8"),
            (VIEWER_ADDRESS_HEADER, "1.2.3.4:5678"),
        ]);
        assert_eq!(off.client_key(peer, &both), peer);
        assert_eq!(on.client_key(peer, &both), ipv4(1, 2, 3, 4));
    }

    #[test]
    fn trusted_mode_gives_each_viewer_behind_one_edge_its_own_bucket() {
        let limiter = RateLimiter::new(0.001, 1).with_trusted_proxy(true);
        let edge = ipv4(203, 0, 113, 9);
        let viewer_a = headers(&[(VIEWER_ADDRESS_HEADER, "1.2.3.4:5678")]);
        let viewer_b = headers(&[(VIEWER_ADDRESS_HEADER, "5.6.7.8:1234")]);
        let start = Instant::now();

        // Viewer A spends its only token and is limited on the next request.
        let a = limiter.client_key(edge, &viewer_a);
        assert_eq!(limiter.check_at(a, start), RateDecision::Allowed);
        assert!(matches!(
            limiter.check_at(a, start),
            RateDecision::Limited { .. }
        ));
        // Viewer B, behind the same edge peer, still has a full bucket.
        let b = limiter.client_key(edge, &viewer_b);
        assert_eq!(limiter.check_at(b, start), RateDecision::Allowed);
        // And a request without the header shares the edge peer's bucket.
        let fallback = limiter.client_key(edge, &headers(&[]));
        assert_eq!(fallback, edge);
        assert_eq!(limiter.check_at(fallback, start), RateDecision::Allowed);
        assert!(matches!(
            limiter.check_at(fallback, start),
            RateDecision::Limited { .. }
        ));
    }

    #[test]
    fn default_mode_collapses_viewers_behind_one_edge_onto_the_peer_bucket() {
        // Documents the pre-existing behaviour: with trusted-proxy off, the
        // viewer header is ignored, so two viewers behind one edge share the
        // peer bucket.
        let limiter = RateLimiter::new(0.001, 1);
        let edge = ipv4(203, 0, 113, 9);
        let viewer_a = headers(&[(VIEWER_ADDRESS_HEADER, "1.2.3.4:5678")]);
        let viewer_b = headers(&[(VIEWER_ADDRESS_HEADER, "5.6.7.8:1234")]);
        let start = Instant::now();

        assert_eq!(limiter.client_key(edge, &viewer_a), edge);
        assert_eq!(limiter.client_key(edge, &viewer_b), edge);
        assert_eq!(limiter.check_at(edge, start), RateDecision::Allowed);
        assert!(matches!(
            limiter.check_at(edge, start),
            RateDecision::Limited { .. }
        ));
    }
}
