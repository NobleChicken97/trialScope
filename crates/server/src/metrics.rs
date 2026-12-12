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
//! `/metrics` is not public. When `BROWS_PRIV_ADMIN_TOKEN` is configured the
//! scrape must present it (the same credential as `POST /admin/reload`); when it
//! is not configured the route answers `404` instead of serving, so an
//! unconfigured deployment does not advertise the endpoint. The origin port is
//! in addition reachable only from `CloudFront`'s origin-facing prefix list,
//! not from the public internet (see `infra/modules/compute`).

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

/// Query-length bucket labels, by whitespace-delimited term count.
///
/// Fixed by the 2026-12-13 court condition: search demand must be measurable
/// by query length without recording the query. The labels are the inclusive
/// term-count range each bucket covers; the last one is open-ended.
pub const QUERY_SHAPE_BUCKETS: [&str; 6] = ["1", "2", "3-4", "5-8", "9-16", "17+"];

/// One query-length bucket: its fixed label and the demand counted in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryShapeBucket {
    /// Label from [`QUERY_SHAPE_BUCKETS`], e.g. `3-4`.
    pub label: &'static str,
    /// Successful searches whose query fell in this bucket.
    pub count: u64,
}

/// Aggregate search demand by query length: six counters and their sum.
///
/// This snapshot is the whole of what the server retains about query shape.
/// It carries no query text, no raw term count, no IP address, no profile and
/// no per-user identifier: it is a distribution over a fixed set of buckets,
/// and a single bucket holds at least one search, so nothing narrower than the
/// bucket can be recovered from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryShapeSnapshot {
    /// Sum of the bucket counts.
    pub total: u64,
    /// One entry per bucket, in [`QUERY_SHAPE_BUCKETS`] order.
    pub buckets: Vec<QueryShapeBucket>,
}

/// Aggregate demand events: successful trial-detail views and successful
/// match requests, as two process-lifetime totals.
///
/// These are the abandonment proxies for the 2026-12-13 court condition:
/// searches are measured by [`QueryShapeSnapshot`], and these two totals show
/// whether a visitor proceeds from a result to a trial page and from a profile
/// to a match. They are totals and nothing else: no query text, profile field,
/// IP address, NCT id or per-user identifier is stored, and neither counter is
/// keyed by anything, so no per-trial, per-profile or per-user figure can be
/// recovered from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemandSnapshot {
    /// Trial detail pages served with a record (HTTP 200).
    pub trial_views: u64,
    /// Match requests answered with a response (HTTP 200).
    pub match_requests: u64,
}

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

/// Aggregated latency summary over every route, derived from the duration
/// histogram.
#[derive(Debug, Clone, PartialEq)]
pub struct LatencySnapshot {
    /// Estimated 50th percentile, in milliseconds.
    pub p50_ms: f64,
    /// Estimated 95th percentile, in milliseconds.
    pub p95_ms: f64,
    /// Estimated 99th percentile, in milliseconds.
    pub p99_ms: f64,
    /// Total number of observations.
    pub count: u64,
    /// `[upper bound in ms, cumulative observations]` per finite bucket.
    ///
    /// Observations above the highest bound are counted in `count` only.
    pub buckets: Vec<[u64; 2]>,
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
    /// Successful search demand by whitespace-delimited term count.
    ///
    /// Process-lifetime only: the counters start at zero when the process
    /// starts and are lost on restart. They follow the other counters across
    /// an index swap because the registry itself is carried over.
    query_shapes: [AtomicU64; QUERY_SHAPE_BUCKETS.len()],
    /// Successful trial-detail views, exposed as `events.trial_views`.
    ///
    /// Process-lifetime only, like the query-shape counters, and counted only
    /// on HTTP 200: a missing trial (404) or a read error (500) is not a view.
    /// Aggregate-only - no NCT id, IP address, profile or per-user identifier
    /// is stored beside the total.
    trial_views: AtomicU64,
    /// Successful match requests, exposed as `events.match_requests`.
    ///
    /// Counted only on HTTP 200, so a rejected, malformed or oversized body is
    /// not demand. Kept separate from the `match_requests_total` Prometheus
    /// counter, which counts every attempt for operations. Aggregate-only - no
    /// profile field, IP address or per-user identifier is stored beside the
    /// total.
    successful_matches: AtomicU64,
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
            query_shapes: std::array::from_fn(|_| AtomicU64::new(0)),
            trial_views: AtomicU64::new(0),
            successful_matches: AtomicU64::new(0),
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

    /// Counts one successful search query by its whitespace-delimited term
    /// count.
    ///
    /// Only the bucket index is retained: the term count itself is dropped as
    /// the bucket is chosen, so no query text, length or IP address can reach
    /// the registry. A zero-term query is ignored; the search handler rejects
    /// one before it gets here.
    pub fn query_shape(&self, terms: usize) {
        let Some(slot) = query_shape_bucket(terms) else {
            return;
        };
        self.query_shapes[slot].fetch_add(1, Ordering::Relaxed);
    }

    /// Aggregate search demand by query length since process start.
    ///
    /// Bucket counts are non-cumulative and `total` is their sum, so the
    /// snapshot is aggregate-only: it says how many searches were short or
    /// long, never which ones.
    #[must_use]
    pub fn query_shape_snapshot(&self) -> QueryShapeSnapshot {
        let mut total = 0_u64;
        let buckets: Vec<QueryShapeBucket> = QUERY_SHAPE_BUCKETS
            .iter()
            .zip(&self.query_shapes)
            .map(|(label, slot)| {
                let count = slot.load(Ordering::Relaxed);
                total = total.saturating_add(count);
                QueryShapeBucket { label, count }
            })
            .collect();
        QueryShapeSnapshot { total, buckets }
    }

    /// Counts one successful trial-detail view.
    ///
    /// Called from the trial handler only once the stored record was found and
    /// serialized, i.e. on the HTTP 200 path. No NCT id is passed in, so none
    /// can reach the registry.
    pub fn trial_view(&self) {
        self.trial_views.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one match request that was answered with a response.
    ///
    /// Called from the match handler only after a profile passed validation
    /// and produced a result, i.e. on the HTTP 200 path. The profile itself is
    /// never passed in, so no field of it can reach the registry.
    pub fn match_success(&self) {
        self.successful_matches.fetch_add(1, Ordering::Relaxed);
    }

    /// Aggregate demand events since process start.
    ///
    /// Two totals and nothing else: they say how many trial pages were served
    /// and how many matches were answered, never which trial or whose profile.
    #[must_use]
    pub fn demand_snapshot(&self) -> DemandSnapshot {
        DemandSnapshot {
            trial_views: self.trial_views.load(Ordering::Relaxed),
            match_requests: self.successful_matches.load(Ordering::Relaxed),
        }
    }

    /// Latency summary of the request-duration histogram, aggregated over
    /// every route.
    ///
    /// Percentiles are estimated from the fixed buckets with linear
    /// interpolation inside the bucket that holds the rank (the same estimate
    /// as Prometheus `histogram_quantile`). An empty registry reports zeros.
    #[must_use]
    pub fn latency_snapshot(&self) -> LatencySnapshot {
        let durations = self
            .durations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut observed = [0_u64; DURATION_BUCKETS.len()];
        let mut count = 0_u64;
        for histogram in durations.values() {
            count = count.saturating_add(histogram.count);
            for (total, bucket) in observed.iter_mut().zip(histogram.buckets) {
                *total = total.saturating_add(bucket);
            }
        }
        drop(durations);

        let mut cumulative = 0_u64;
        let buckets: Vec<[u64; 2]> = DURATION_BUCKETS
            .iter()
            .zip(observed)
            .map(|((_, bound_ms), bucket)| {
                cumulative = cumulative.saturating_add(bucket);
                [*bound_ms, cumulative]
            })
            .collect();
        LatencySnapshot {
            p50_ms: percentile(&buckets, count, 0.50),
            p95_ms: percentile(&buckets, count, 0.95),
            p99_ms: percentile(&buckets, count, 0.99),
            count,
            buckets,
        }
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

/// Bucket index of a whitespace-delimited term count, or `None` for zero.
///
/// The boundaries match [`QUERY_SHAPE_BUCKETS`]: 1, 2, 3-4, 5-8, 9-16, 17+.
fn query_shape_bucket(terms: usize) -> Option<usize> {
    match terms {
        0 => None,
        1 => Some(0),
        2 => Some(1),
        3..=4 => Some(2),
        5..=8 => Some(3),
        9..=16 => Some(4),
        _ => Some(5),
    }
}

/// Estimated value at quantile `q` (`0.0..=1.0`) from cumulative buckets.
///
/// The rank `q * count` is interpolated linearly inside the bucket that
/// contains it, exactly like Prometheus `histogram_quantile`; a rank in the
/// `+Inf` tail reports the highest finite bound.
#[allow(clippy::cast_precision_loss)] // Counts and millisecond bounds are exact in f64.
fn percentile(buckets: &[[u64; 2]], count: u64, q: f64) -> f64 {
    if count == 0 {
        return 0.0;
    }
    let rank = q * count as f64;
    let mut lower_bound = 0.0_f64;
    let mut lower_count = 0_u64;
    for &[bound, cumulative] in buckets {
        if cumulative as f64 >= rank {
            let in_bucket = cumulative.saturating_sub(lower_count);
            if in_bucket == 0 {
                return bound as f64;
            }
            let fraction = (rank - lower_count as f64) / in_bucket as f64;
            return lower_bound + (bound as f64 - lower_bound) * fraction;
        }
        lower_bound = bound as f64;
        lower_count = cumulative;
    }
    lower_bound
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

    use super::{DURATION_BUCKETS, DemandSnapshot, Metrics, QUERY_SHAPE_BUCKETS, escape_label};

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
    fn latency_snapshot_interpolates_percentiles_across_routes() {
        let metrics = Metrics::new("v-test");
        metrics.observe_request("/api/v1/search", 200, Duration::from_millis(3));
        metrics.observe_request("/api/v1/search", 200, Duration::from_millis(12));
        metrics.observe_request("/api/v1/match", 200, Duration::from_millis(30));
        metrics.observe_request("/api/v1/match", 200, Duration::from_millis(60));
        metrics.observe_request("/api/v1/match", 200, Duration::from_millis(500));

        let snapshot = metrics.latency_snapshot();
        assert_eq!(snapshot.count, 5);
        assert_eq!(
            snapshot.buckets,
            vec![
                [1, 0],
                [5, 1],
                [10, 1],
                [20, 2],
                [40, 3],
                [100, 4],
                [300, 4],
                [1000, 5],
            ]
        );
        // p50 rank 2.5 lands halfway through the le=40 bucket (20..40);
        // p95 rank 4.75 and p99 rank 4.95 land in the le=1000 bucket
        // (300..1000) at three quarters and 95 hundredths.
        assert!((snapshot.p50_ms - 30.0).abs() < 1e-9, "{}", snapshot.p50_ms);
        assert!(
            (snapshot.p95_ms - 825.0).abs() < 1e-9,
            "{}",
            snapshot.p95_ms
        );
        assert!(
            (snapshot.p99_ms - 965.0).abs() < 1e-9,
            "{}",
            snapshot.p99_ms
        );
    }

    #[test]
    fn empty_registry_reports_zero_latency() {
        let snapshot = Metrics::new("v-test").latency_snapshot();
        assert_eq!(snapshot.count, 0);
        assert_eq!(snapshot.p50_ms, 0.0);
        assert_eq!(snapshot.p95_ms, 0.0);
        assert_eq!(snapshot.p99_ms, 0.0);
        let expected: Vec<[u64; 2]> = DURATION_BUCKETS
            .iter()
            .map(|(_, bound)| [*bound, 0])
            .collect();
        assert_eq!(snapshot.buckets, expected);
    }

    #[test]
    fn latency_in_the_infinite_tail_reports_the_highest_bound() {
        let metrics = Metrics::new("v-test");
        metrics.observe_request("/api/v1/search", 200, Duration::from_millis(1500));

        let snapshot = metrics.latency_snapshot();
        assert_eq!(snapshot.count, 1);
        // The observation is beyond the last finite bucket, so it counts in
        // `count` but in no bucket.
        assert_eq!(
            snapshot.buckets.iter().map(|bucket| bucket[1]).sum::<u64>(),
            0
        );
        assert!(
            (snapshot.p50_ms - 1000.0).abs() < 1e-9,
            "{}",
            snapshot.p50_ms
        );
    }

    #[test]
    fn query_shape_buckets_cover_every_term_count() {
        let metrics = Metrics::new("v-test");
        for terms in 1..=17 {
            metrics.query_shape(terms);
        }
        // Zero terms never reaches the registry: the handler rejects it first.
        metrics.query_shape(0);

        let snapshot = metrics.query_shape_snapshot();
        assert_eq!(snapshot.total, 17);
        let labels: Vec<&str> = snapshot.buckets.iter().map(|bucket| bucket.label).collect();
        assert_eq!(labels, QUERY_SHAPE_BUCKETS);
        let counts: Vec<u64> = snapshot.buckets.iter().map(|bucket| bucket.count).collect();
        // Over 1..=17: 1, 2, 3-4, 5-8, 9-16, 17+.
        assert_eq!(counts, vec![1, 1, 2, 4, 8, 1]);
        assert_eq!(
            counts.iter().sum::<u64>(),
            snapshot.total,
            "total is the sum of the buckets"
        );

        // A long natural-language query lands in the open-ended bucket, which
        // already holds the 17-term observation above.
        metrics.query_shape(1_000);
        let after = metrics.query_shape_snapshot();
        assert_eq!(after.total, 18);
        assert_eq!(after.buckets.last().map(|bucket| bucket.count), Some(2));
    }

    #[test]
    fn demand_events_start_at_zero_and_count_independently() {
        let metrics = Metrics::new("v-test");
        let empty = metrics.demand_snapshot();
        assert_eq!(empty.trial_views, 0);
        assert_eq!(empty.match_requests, 0);

        metrics.trial_view();
        metrics.trial_view();
        metrics.match_success();

        assert_eq!(
            metrics.demand_snapshot(),
            DemandSnapshot {
                trial_views: 2,
                match_requests: 1,
            }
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
