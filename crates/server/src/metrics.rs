//! Minimal std-only Prometheus metrics registry.
//!
//! PRD section 15.6 asks for request rate, stage latencies, cache hit rate,
//! index version, resident memory, errors and rate-limit hits. This module
//! keeps that surface small and dependency-free: plain counters live in
//! [`AtomicU64`]s, labeled counters and the latency histogram in
//! mutex-guarded maps, and [`Metrics::render`] writes the Prometheus text
//! exposition format (version 0.0.4).
//!
//! The registry is per [`crate::state::AppState`] instance, not global, so
//! tests assert on their own registry without cross-test interference.
//!
//! `/metrics` is intentionally unauthenticated. The deployed instance is a
//! single-node server reachable only through the project's own edge (the
//! static frontend on S3/CloudFront with the API behind it, no public load
//! balancer), so the endpoint is assumed to sit on a private network and is
//! not exposed to the public internet. If that assumption ever stops holding,
//! put it behind the admin token or a network policy before exposing it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::Duration;

/// Latency histogram bucket upper bounds: exposition label and milliseconds.
///
/// Fixed by the brief: 1, 5, 10, 20, 40, 100, 300 and 1000 ms.
pub const DURATION_BUCKETS: [(&str, u64); 8] = [
    ("0.001", 1),
    ("0.005", 5),
    ("0.01", 10),
    ("0.02", 20),
    ("0.04", 40),
    ("0.1", 100),
    ("0.3", 300),
    ("1", 1000),
];

/// Assumed page size for `/proc/self/statm`, in bytes.
///
/// 4 KiB is the page size on the `x86_64` WSL2 target and on the common Linux
/// builds this project runs on; a kernel with a different page size would
/// make the resident-memory gauge off by that factor.
const PAGE_SIZE_BYTES: u64 = 4096;

/// Non-cumulative bucket counts plus the sum and count of observations.
#[derive(Clone, Copy, Default)]
struct Histogram {
    /// Observations per bucket; the last bucket is `+Inf` at render time.
    buckets: [u64; DURATION_BUCKETS.len()],
    /// Sum of observed durations in seconds.
    sum_seconds: f64,
    /// Total number of observations.
    count: u64,
}

impl Histogram {
    /// Records one observation.
    fn observe(&mut self, duration: Duration) {
        for (slot, (_, bound_ms)) in self.buckets.iter_mut().zip(DURATION_BUCKETS) {
            if duration <= Duration::from_millis(bound_ms) {
                *slot += 1;
                break;
            }
        }
        self.sum_seconds += duration.as_secs_f64();
        self.count += 1;
    }
}

/// Atomic counters and mutex-guarded labeled series for one server instance.
pub struct Metrics {
    /// `http_requests_total{route,status}`.
    http_requests: Mutex<BTreeMap<(String, u16), u64>>,
    /// `http_request_duration_seconds` histogram per route.
    durations: Mutex<BTreeMap<String, Histogram>>,
    /// `search_queries_total`.
    search_queries: AtomicU64,
    /// `match_requests_total`.
    match_requests: AtomicU64,
    /// `match_grouped_total{verdict}`.
    match_grouped: Mutex<BTreeMap<String, u64>>,
    /// `cache_hits_total`.
    cache_hits: AtomicU64,
    /// `cache_misses_total`.
    cache_misses: AtomicU64,
    /// `rate_limited_total`.
    rate_limited: AtomicU64,
    /// Value of the `index_version{version}` info gauge; replaced on a hot
    /// index swap without resetting the counters above.
    index_version: RwLock<String>,
}

impl Metrics {
    /// Creates an empty registry that reports `index_version` as the served
    /// index version.
    #[must_use]
    pub fn new(index_version: impl Into<String>) -> Self {
        Self {
            http_requests: Mutex::new(BTreeMap::new()),
            durations: Mutex::new(BTreeMap::new()),
            search_queries: AtomicU64::new(0),
            match_requests: AtomicU64::new(0),
            match_grouped: Mutex::new(BTreeMap::new()),
            cache_hits: AtomicU64::new(0),
            cache_misses: AtomicU64::new(0),
            rate_limited: AtomicU64::new(0),
            index_version: RwLock::new(index_version.into()),
        }
    }

    /// Replaces the served index version shown by the `index_version` gauge.
    pub fn set_index_version(&self, version: impl Into<String>) {
        let mut current = self
            .index_version
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *current = version.into();
    }

    /// Records one served HTTP request.
    pub fn observe_request(&self, route: &str, status: u16, duration: Duration) {
        {
            let mut requests = self
                .http_requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *requests.entry((route.to_owned(), status)).or_insert(0) += 1;
        }
        let mut durations = self
            .durations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        durations
            .entry(route.to_owned())
            .or_default()
            .observe(duration);
    }

    /// Counts one search query.
    pub fn search_query(&self) {
        self.search_queries.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one match request.
    pub fn match_request(&self) {
        self.match_requests.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one grouped match result under `verdict`.
    pub fn match_verdict(&self, verdict: &str) {
        let mut grouped = self
            .match_grouped
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *grouped.entry(verdict.to_owned()).or_insert(0) += 1;
    }

    /// Counts one query-cache hit.
    pub fn cache_hit(&self) {
        self.cache_hits.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one query-cache miss.
    pub fn cache_miss(&self) {
        self.cache_misses.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one request rejected by the rate limiter.
    pub fn rate_limited(&self) {
        self.rate_limited.fetch_add(1, Ordering::Relaxed);
    }

    /// Renders every registered series in the Prometheus text format.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();

        out.push_str("# HELP http_requests_total HTTP requests by route and status.\n");
        out.push_str("# TYPE http_requests_total counter\n");
        {
            let requests = self
                .http_requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for ((route, status), count) in requests.iter() {
                let _ = writeln!(
                    out,
                    "http_requests_total{{route=\"{}\",status=\"{status}\"}} {count}",
                    escape_label(route)
                );
            }
        }

        out.push_str(
            "# HELP http_request_duration_seconds HTTP request duration in seconds by route.\n",
        );
        out.push_str("# TYPE http_request_duration_seconds histogram\n");
        {
            let durations = self
                .durations
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for (route, histogram) in durations.iter() {
                push_histogram(&mut out, route, histogram);
            }
        }

        push_counter(
            &mut out,
            "search_queries_total",
            "Search queries served.",
            self.search_queries.load(Ordering::Relaxed),
        );
        push_counter(
            &mut out,
            "match_requests_total",
            "Eligibility match requests served.",
            self.match_requests.load(Ordering::Relaxed),
        );

        out.push_str("# HELP match_grouped_total Match results by grouped verdict.\n");
        out.push_str("# TYPE match_grouped_total counter\n");
        {
            let grouped = self
                .match_grouped
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for (verdict, count) in grouped.iter() {
                let _ = writeln!(
                    out,
                    "match_grouped_total{{verdict=\"{}\"}} {count}",
                    escape_label(verdict)
                );
            }
        }

        push_counter(
            &mut out,
            "cache_hits_total",
            "Query-cache hits.",
            self.cache_hits.load(Ordering::Relaxed),
        );
        push_counter(
            &mut out,
            "cache_misses_total",
            "Query-cache misses.",
            self.cache_misses.load(Ordering::Relaxed),
        );
        push_counter(
            &mut out,
            "rate_limited_total",
            "Requests rejected by the rate limiter.",
            self.rate_limited.load(Ordering::Relaxed),
        );

        out.push_str("# HELP index_version Index version currently served.\n");
        out.push_str("# TYPE index_version gauge\n");
        let index_version = self
            .index_version
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(
            out,
            "index_version{{version=\"{}\"}} 1",
            escape_label(&index_version)
        );
        drop(index_version);

        if let Some(bytes) = resident_memory_bytes() {
            out.push_str(
                "# HELP process_resident_memory_bytes Resident memory size of the process in bytes.\n",
            );
            out.push_str("# TYPE process_resident_memory_bytes gauge\n");
            let _ = writeln!(out, "process_resident_memory_bytes {bytes}");
        }

        out
    }
}

/// Appends the histogram series of one route: cumulative buckets, `+Inf`,
/// sum and count.
fn push_histogram(out: &mut String, route: &str, histogram: &Histogram) {
    let route = escape_label(route);
    let mut cumulative = 0_u64;
    for (slot, (label, _)) in DURATION_BUCKETS.iter().enumerate() {
        cumulative += histogram.buckets[slot];
        let _ = writeln!(
            out,
            "http_request_duration_seconds_bucket{{route=\"{route}\",le=\"{label}\"}} {cumulative}"
        );
    }
    let _ = writeln!(
        out,
        "http_request_duration_seconds_bucket{{route=\"{route}\",le=\"+Inf\"}} {}",
        histogram.count
    );
    let _ = writeln!(
        out,
        "http_request_duration_seconds_sum{{route=\"{route}\"}} {:.6}",
        histogram.sum_seconds
    );
    let _ = writeln!(
        out,
        "http_request_duration_seconds_count{{route=\"{route}\"}} {}",
        histogram.count
    );
}

/// Appends one unlabeled counter series with its HELP and TYPE lines.
fn push_counter(out: &mut String, name: &str, help: &str, value: u64) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} counter");
    let _ = writeln!(out, "{name} {value}");
}

/// Escapes a Prometheus label value: backslash, double quote and newline.
fn escape_label(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Resident set size of this process in bytes, read from `/proc/self/statm`.
///
/// Returns `None` when the file is unavailable (non-Linux hosts) or cannot be
/// parsed. The second statm field is the resident page count; pages are
/// assumed to be [`PAGE_SIZE_BYTES`].
#[must_use]
pub fn resident_memory_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let resident_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(resident_pages.saturating_mul(PAGE_SIZE_BYTES))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use super::{Metrics, escape_label};

    /// One parsed exposition sample: name, labels and value.
    type Sample = (String, BTreeMap<String, String>, f64);

    /// Splits a label set on commas that are not inside a quoted value.
    fn parse_labels(inner: &str) -> BTreeMap<String, String> {
        let mut labels = BTreeMap::new();
        let mut key = String::new();
        let mut value = String::new();
        let mut in_value = false;
        let mut escaped = false;
        let mut chars = inner.chars().peekable();
        while let Some(character) = chars.next() {
            if escaped {
                value.push(character);
                escaped = false;
            } else if in_value {
                match character {
                    '\\' => escaped = true,
                    '"' => {
                        labels.insert(key.trim().to_owned(), value.clone());
                        key.clear();
                        value.clear();
                        in_value = false;
                    }
                    other => value.push(other),
                }
            } else {
                match character {
                    '=' => {
                        if chars.peek() == Some(&'"') {
                            let _ = chars.next();
                            in_value = true;
                        }
                    }
                    ',' => key.clear(),
                    other => key.push(other),
                }
            }
        }
        assert!(!in_value, "unterminated label value in {inner:?}");
        labels
    }

    /// Parses a Prometheus text exposition into samples, validating syntax.
    fn parse_exposition(text: &str) -> Vec<Sample> {
        let mut samples = Vec::new();
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (head, value) = line.rsplit_once(' ').expect("sample has a value");
            let value: f64 = value.parse().expect("sample value is numeric");
            assert!(value.is_finite(), "sample value must be finite: {line}");
            let (name, labels) = match head.split_once('{') {
                Some((name, rest)) => (
                    name.to_owned(),
                    parse_labels(rest.strip_suffix('}').expect("closing brace")),
                ),
                None => (head.to_owned(), BTreeMap::new()),
            };
            assert!(!name.is_empty(), "sample has a name: {line}");
            samples.push((name, labels, value));
        }
        samples
    }

    /// Value of the first sample named `name` whose labels include `labels`.
    fn sample_value(samples: &[Sample], name: &str, labels: &[(&str, &str)]) -> Option<f64> {
        samples
            .iter()
            .find(|(sample, sample_labels, _)| {
                sample == name
                    && labels.iter().all(|(key, value)| {
                        sample_labels
                            .get(*key)
                            .is_some_and(|actual| actual == value)
                    })
            })
            .map(|(_, _, value)| *value)
    }

    #[test]
    fn exposition_parses_and_carries_every_metric() {
        let metrics = Metrics::new("v-test");
        metrics.search_query();
        metrics.match_request();
        metrics.match_verdict("likely_eligible");
        metrics.match_verdict("likely_eligible");
        metrics.match_verdict("possibly_eligible");
        metrics.cache_hit();
        metrics.cache_miss();
        metrics.rate_limited();

        let text = metrics.render();
        let samples = parse_exposition(&text);
        let find = |name: &str, labels: &[(&str, &str)]| sample_value(&samples, name, labels);

        assert_eq!(find("search_queries_total", &[]), Some(1.0));
        assert_eq!(find("match_requests_total", &[]), Some(1.0));
        assert_eq!(
            find("match_grouped_total", &[("verdict", "likely_eligible")]),
            Some(2.0)
        );
        assert_eq!(find("cache_hits_total", &[]), Some(1.0));
        assert_eq!(find("cache_misses_total", &[]), Some(1.0));
        assert_eq!(find("rate_limited_total", &[]), Some(1.0));
        assert_eq!(find("index_version", &[("version", "v-test")]), Some(1.0));

        // Every sample's name is a declared metric or a histogram suffix.
        let types: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix("# TYPE "))
            .filter_map(|line| line.split_once(' ').map(|(name, _)| name))
            .collect();
        assert_ne!(types.len(), 0);
        for (name, _, _) in &samples {
            assert!(
                types
                    .iter()
                    .any(|declared| name == declared || name.starts_with(&format!("{declared}_"))),
                "{name} has no TYPE declaration"
            );
        }
    }

    #[test]
    fn http_metrics_count_requests_and_histogram_buckets() {
        let metrics = Metrics::new("v-test");
        metrics.observe_request("/api/v1/search", 200, Duration::from_millis(3));
        metrics.observe_request("/api/v1/search", 200, Duration::from_millis(12));
        metrics.observe_request("/api/v1/match", 429, Duration::from_millis(1500));

        let samples = parse_exposition(&metrics.render());
        let find = |name: &str, labels: &[(&str, &str)]| sample_value(&samples, name, labels);

        assert_eq!(
            find(
                "http_requests_total",
                &[("route", "/api/v1/search"), ("status", "200")]
            ),
            Some(2.0)
        );
        assert_eq!(
            find(
                "http_requests_total",
                &[("route", "/api/v1/match"), ("status", "429")]
            ),
            Some(1.0)
        );

        // Two 200s at 3 ms and 12 ms land in le=0.005 and le=0.02 respectively;
        // the 1.5 s 429 lands in +Inf only.
        assert_eq!(
            find(
                "http_request_duration_seconds_bucket",
                &[("route", "/api/v1/search"), ("le", "0.005")]
            ),
            Some(1.0)
        );
        assert_eq!(
            find(
                "http_request_duration_seconds_bucket",
                &[("route", "/api/v1/search"), ("le", "0.02")]
            ),
            Some(2.0)
        );
        assert_eq!(
            find(
                "http_request_duration_seconds_bucket",
                &[("route", "/api/v1/search"), ("le", "+Inf")]
            ),
            Some(2.0)
        );
        assert_eq!(
            find(
                "http_request_duration_seconds_count",
                &[("route", "/api/v1/search")]
            ),
            Some(2.0)
        );
        assert_eq!(
            find(
                "http_request_duration_seconds_bucket",
                &[("route", "/api/v1/match"), ("le", "1")]
            ),
            Some(0.0)
        );
        assert_eq!(
            find(
                "http_request_duration_seconds_bucket",
                &[("route", "/api/v1/match"), ("le", "+Inf")]
            ),
            Some(1.0)
        );
    }

    #[test]
    fn label_values_are_escaped() {
        assert_eq!(escape_label("plain"), "plain");
        assert_eq!(escape_label("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");

        let metrics = Metrics::new("v\"1");
        metrics.observe_request("/weird\"route", 200, Duration::from_millis(1));
        let text = metrics.render();
        assert!(text.contains("route=\"/weird\\\"route\""), "{text}");
        assert!(text.contains("version=\"v\\\"1\""), "{text}");
        let samples = parse_exposition(&text);
        assert!(samples.iter().any(|(name, labels, _)| {
            name == "http_requests_total"
                && labels.get("route") == Some(&"/weird\"route".to_owned())
        }));
    }
}
