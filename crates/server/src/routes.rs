//! axum routes and handlers for the public API v1.
//!
//! Endpoints: `/healthz`, `/api/v1/search`, `/api/v1/trial/{nct_id}`,
//! `/api/v1/trial/{nct_id}/fhir` (the FHIR R4 `ResearchStudy` export),
//! `/api/v1/stats`, `POST /api/v1/match`, `POST /api/v1/profile/extract` and
//! the authenticated `POST /admin/reload` hot-swap hook. Every JSON response
//! carries the safety statement. The search query is capped at
//! [`MAX_QUERY_CHARS`] characters, `k` at [`MAX_K`], the match and extract
//! bodies at [`crate::matching::MAX_MATCH_BODY_BYTES`] bytes, and every request
//! runs under a global [`REQUEST_TIMEOUT`] (the admin reload gets
//! [`ADMIN_RELOAD_TIMEOUT`] because it reopens the whole index).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Extension, MatchedPath, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use browspriv_eligibility::{Criterion, RuleSet};

use crate::SAFETY_STATEMENT;
use crate::export;
use crate::logging::{LogEvent, Logger, RequestContext};
use crate::matching;
use crate::metrics::{DemandSnapshot, LatencySnapshot, QueryShapeSnapshot};
use crate::profile;
use crate::rate_limit::{self, RateDecision, RateLimiter};
use crate::search::{self, AttributeFilter, FilterMode, SearchResult, SexFilter};
use crate::state::CacheKey;
use crate::suggest;
use crate::swap::ServerState;

/// Number of results returned when `k` is not given.
pub const DEFAULT_K: usize = 10;

/// Maximum number of results one request may return.
pub const MAX_K: usize = 100;

/// Maximum number of results an export request (`format=csv|trec|json`) may
/// return.
pub const MAX_EXPORT_K: usize = 1000;

/// Maximum query length in characters.
pub const MAX_QUERY_CHARS: usize = 512;

/// Global request timeout.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Request timeout for `POST /admin/reload`: it reopens the whole index.
pub const ADMIN_RELOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// Query parameters of the search endpoint.
#[derive(Debug, Deserialize)]
pub struct SearchParams {
    /// Query text.
    pub q: Option<String>,
    /// Number of results, default [`DEFAULT_K`], capped at [`MAX_K`] (or
    /// [`MAX_EXPORT_K`] when `format` is given).
    pub k: Option<usize>,
    /// Age of the searcher in whole years; a trial matches when its age
    /// window contains it.
    pub age_years: Option<u8>,
    /// Sex of the searcher; a trial matches when it is open to that sex.
    pub sex: Option<SexParam>,
    /// Rescore the top candidates with the reranker (default off; `on`
    /// answers 400 when no model is loaded).
    pub rerank: Option<Toggle>,
    /// Concept expansion for this request, overriding the process default.
    pub expand: Option<Toggle>,
    /// Order of the returned pool (default relevance).
    pub sort: Option<SortParam>,
    /// Response format (default JSON; any explicit format lifts the `k` cap
    /// to [`MAX_EXPORT_K`]).
    pub format: Option<FormatParam>,
    /// Reference latitude in degrees (-90..=90); must be given with `lon`.
    pub lat: Option<f64>,
    /// Reference longitude in degrees (-180..=180); must be given with `lat`.
    pub lon: Option<f64>,
    /// Radius in kilometres around (`lat`, `lon`); must be given with both
    /// and be > 0 and at most [`MAX_RADIUS_KM`].
    pub radius_km: Option<f64>,
}

/// Maximum `radius_km` accepted by the search endpoint.
pub const MAX_RADIUS_KM: f64 = 20_000.0;

/// Query parameters of the suggest endpoint.
#[derive(Debug, Deserialize)]
pub struct SuggestParams {
    /// Prefix text; shorter than [`suggest::MIN_PREFIX_CHARS`] returns an
    /// empty list.
    pub q: Option<String>,
    /// Maximum number of suggestions, default [`suggest::DEFAULT_LIMIT`],
    /// clamped to `1..=`[`suggest::MAX_LIMIT`].
    pub limit: Option<usize>,
}

/// Boolean `on|off` query values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Toggle {
    /// Enabled.
    On,
    /// Disabled.
    Off,
}

impl Toggle {
    /// The boolean the toggle stands for.
    #[must_use]
    pub fn enabled(self) -> bool {
        matches!(self, Self::On)
    }
}

/// `sort` values of the search endpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortParam {
    /// Ranking order.
    #[default]
    Relevance,
    /// Start date, most recent first.
    StartDate,
    /// Target enrollment, largest first.
    Enrollment,
    /// Nearest-site distance from (`lat`, `lon`), smallest first.
    Distance,
}

impl From<SortParam> for search::SortOrder {
    fn from(raw: SortParam) -> Self {
        match raw {
            SortParam::Relevance => Self::Relevance,
            SortParam::StartDate => Self::StartDate,
            SortParam::Enrollment => Self::Enrollment,
            SortParam::Distance => Self::Distance,
        }
    }
}

/// `format` values of the search endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatParam {
    /// The standard JSON response.
    Json,
    /// One CSV row per result.
    Csv,
    /// One TREC run line per result.
    Trec,
}

/// Sex values accepted by the search endpoint.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SexParam {
    /// Female searcher.
    Female,
    /// Male searcher.
    Male,
    /// Neither female nor male.
    Other,
    /// No restriction.
    All,
}

impl From<SexParam> for SexFilter {
    fn from(raw: SexParam) -> Self {
        match raw {
            SexParam::Female => Self::Female,
            SexParam::Male => Self::Male,
            SexParam::Other => Self::Other,
            SexParam::All => Self::All,
        }
    }
}

impl SearchParams {
    /// Builds the attribute filter from the search parameters.
    ///
    /// `None` when no attribute filter is requested. Years are converted to
    /// days with 365 days per year, the same convention as the match request
    /// (`crate::matching::MatchRequest`).
    #[must_use]
    pub fn attribute_filter(&self) -> Option<(AttributeFilter, FilterMode)> {
        let filter = AttributeFilter {
            age_days: self.age_years.map(|years| u32::from(years) * 365),
            sex: self.sex.map(SexFilter::from),
            ..AttributeFilter::default()
        };
        (filter != AttributeFilter::default()).then_some((filter, FilterMode::Pre))
    }
}

/// Ranked results shared with the query cache: cloning the handle is cheap
/// and serialization reads through it without copying the result set.
#[derive(Debug, Clone)]
pub struct SearchResults(Arc<Vec<SearchResult>>);

impl Serialize for SearchResults {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.0.as_slice().serialize(serializer)
    }
}

/// Search response body.
#[derive(Debug, Serialize)]
pub struct SearchResponse {
    /// Ranked results.
    pub results: SearchResults,
    /// Wall-clock time spent on the request.
    pub took_ms: u64,
    /// Safety statement.
    pub safety: &'static str,
    /// Optional "did you mean" correction. Present only when the search
    /// returned no results and a correction exists; results are never
    /// rewritten with it. Omitted from clean responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub did_you_mean: Option<crate::spell::DidYouMean>,
}

/// Suggest response body.
#[derive(Debug, Serialize)]
pub struct SuggestResponse {
    /// Suggestions ranked by document frequency, then alphabetically.
    pub suggestions: Vec<suggest::Suggestion>,
    /// Wall-clock time spent on the request.
    pub took_ms: u64,
    /// Safety statement.
    pub safety: &'static str,
}

/// Stats response body.
#[derive(Debug, Serialize)]
pub struct StatsResponse {
    /// Number of indexed documents.
    pub documents: usize,
    /// Index version from the manifest.
    pub index_version: String,
    /// Registry snapshot date.
    pub snapshot_date: String,
    /// Dictionary entries, summed over segments.
    pub terms: usize,
    /// Number of segments.
    pub segments: usize,
    /// Request latency summary from the duration histogram.
    pub latency: LatencyResponse,
    /// Search demand by query length, aggregate only.
    pub query_shapes: QueryShapesResponse,
    /// Successful trial views and match requests, aggregate only.
    pub events: EventsResponse,
    /// Safety statement.
    pub safety: &'static str,
}

/// One fixed query-length bucket.
#[derive(Debug, Serialize)]
pub struct QueryShapeBucketResponse {
    /// Bucket label: `1`, `2`, `3-4`, `5-8`, `9-16` or `17+` terms.
    pub label: &'static str,
    /// Successful searches in this bucket since process start.
    pub count: u64,
}

/// Search demand by query length: six bucket counts and their sum.
///
/// Aggregate-only by design, and the only shape data the server keeps: it
/// never records query text, raw term counts, IP addresses, profiles or any
/// per-user identifier. This is the 2026-12-13 court condition implemented as
/// measurement without surveillance: how many searches were short or long,
/// never which ones. Counts are process-lifetime and reset on restart.
#[derive(Debug, Serialize)]
pub struct QueryShapesResponse {
    /// Sum of the bucket counts.
    pub total: u64,
    /// One entry per fixed bucket, in contract order.
    pub buckets: Vec<QueryShapeBucketResponse>,
}

impl From<QueryShapeSnapshot> for QueryShapesResponse {
    fn from(snapshot: QueryShapeSnapshot) -> Self {
        Self {
            total: snapshot.total,
            buckets: snapshot
                .buckets
                .into_iter()
                .map(|bucket| QueryShapeBucketResponse {
                    label: bucket.label,
                    count: bucket.count,
                })
                .collect(),
        }
    }
}

/// Aggregate demand events: successful trial views and match requests.
///
/// Abandonment proxies, not user tracking: two process-lifetime totals behind
/// which there is no per-trial identifier, no profile, no query text, no IP
/// address and no cookie. They say how many trial pages were served and how
/// many matches were answered, never which trial or which person. Counts reset
/// when the process restarts.
#[derive(Debug, Serialize)]
pub struct EventsResponse {
    /// Trial detail requests that returned a record (HTTP 200).
    pub trial_views: u64,
    /// Match requests answered with a response (HTTP 200).
    pub match_requests: u64,
}

impl From<DemandSnapshot> for EventsResponse {
    fn from(snapshot: DemandSnapshot) -> Self {
        Self {
            trial_views: snapshot.trial_views,
            match_requests: snapshot.match_requests,
        }
    }
}

/// Latency summary derived from the request-duration histogram.
#[derive(Debug, Serialize)]
pub struct LatencyResponse {
    /// Estimated 50th percentile, in milliseconds.
    pub p50_ms: f64,
    /// Estimated 95th percentile, in milliseconds.
    pub p95_ms: f64,
    /// Estimated 99th percentile, in milliseconds.
    pub p99_ms: f64,
    /// Total requests observed.
    pub count: u64,
    /// `[upper bound in ms, cumulative count]` per finite bucket.
    pub buckets: Vec<[u64; 2]>,
}

impl From<LatencySnapshot> for LatencyResponse {
    fn from(snapshot: LatencySnapshot) -> Self {
        Self {
            p50_ms: snapshot.p50_ms,
            p95_ms: snapshot.p95_ms,
            p99_ms: snapshot.p99_ms,
            count: snapshot.count,
            buckets: snapshot.buckets,
        }
    }
}

/// One parsed criterion returned by the trial detail endpoint.
#[derive(Debug, Serialize)]
pub struct CriterionResponse {
    /// Identifier unique within the trial's rule set.
    pub id: u32,
    /// `inclusion` or `exclusion`.
    pub polarity: &'static str,
    /// Criterion kind, on-disk spelling (`age`, `lab_value`, ...).
    pub kind: &'static str,
    /// Parser confidence in `0.0..=1.0`.
    pub confidence: f32,
    /// Original criterion text.
    pub text: String,
    /// Byte span of the original text, `[start, end]`.
    pub span: [u32; 2],
}

impl From<&Criterion> for CriterionResponse {
    fn from(criterion: &Criterion) -> Self {
        Self {
            id: criterion.id,
            polarity: crate::rules::polarity_name(criterion.polarity),
            kind: crate::rules::kind_name(criterion.kind),
            confidence: criterion.confidence,
            text: criterion.text.clone(),
            span: [criterion.span.0, criterion.span.1],
        }
    }
}

/// Cap on the parsed criteria returned by the trial detail endpoint.
pub const MAX_ELIGIBLE_CRITERIA: usize = 500;

/// Parsed criteria of a trial, sorted by span start and capped at
/// [`MAX_ELIGIBLE_CRITERIA`].
///
/// An absent rule set yields an empty list: trial detail never fails over
/// missing rules.
fn eligible_criteria(rules: Option<&RuleSet>) -> Vec<CriterionResponse> {
    let Some(rules) = rules else {
        return Vec::new();
    };
    let mut criteria: Vec<CriterionResponse> =
        rules.criteria.iter().map(CriterionResponse::from).collect();
    criteria.sort_by_key(|criterion| criterion.span[0]);
    criteria.truncate(MAX_ELIGIBLE_CRITERIA);
    criteria
}

/// Error response body.
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    /// Human-readable error message.
    pub error: String,
    /// Safety statement.
    pub safety: &'static str,
}

/// Response body of a successful `POST /admin/reload`.
#[derive(Debug, Serialize)]
pub struct ReloadResponse {
    /// Version that was serving before the swap.
    pub previous_version: String,
    /// Version now serving.
    pub index_version: String,
    /// Directory the new version was opened from.
    pub index_dir: String,
    /// Monotonic swap counter.
    pub generation: u64,
    /// Time spent loading and swapping, in milliseconds.
    pub took_ms: u64,
    /// Safety statement.
    pub safety: &'static str,
}

/// Runtime configuration of the router.
#[derive(Clone)]
pub struct ServerConfig {
    /// Token-bucket limiter shared by every request of this router.
    pub limiter: Arc<RateLimiter>,
    /// Structured log destination.
    pub logger: Logger,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            limiter: Arc::new(RateLimiter::new(
                rate_limit::DEFAULT_RPS,
                rate_limit::DEFAULT_BURST,
            )),
            logger: Logger::stdout(),
        }
    }
}

impl ServerConfig {
    /// Reads the rate-limit overrides from the environment
    /// (`BROWS_PRIV_RATE_LIMIT_RPS`, `BROWS_PRIV_RATE_LIMIT_BURST`) plus the
    /// opt-in trusted-proxy flag (`BROWS_PRIV_TRUSTED_PROXY`, off by default)
    /// and logs to standard output.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            limiter: Arc::new(RateLimiter::from_env()),
            logger: Logger::stdout(),
        }
    }
}

/// Builds the application router with `state` attached and default
/// configuration (default rate limits, stdout logs).
pub fn router(state: Arc<ServerState>) -> Router {
    router_with_config(state, ServerConfig::default())
}

/// Builds the application router with `state` and explicit `config`.
pub fn router_with_config(state: Arc<ServerState>, config: ServerConfig) -> Router {
    let observability = Arc::new(Observability {
        metrics: Arc::clone(state.metrics()),
        limiter: config.limiter,
        logger: config.logger,
    });
    Router::new()
        .route("/healthz", get(healthz))
        .route("/metrics", get(metrics_handler))
        .route("/api/v1/search", get(search_handler))
        .route("/api/v1/suggest", get(suggest_handler))
        .route("/api/v1/match", post(match_handler))
        .route("/api/v1/profile/extract", post(extract_handler))
        .route("/api/v1/trial/{nct_id}", get(trial_handler))
        .route("/api/v1/trial/{nct_id}/fhir", get(trial_fhir_handler))
        .route("/api/v1/stats", get(stats_handler))
        .route("/admin/reload", post(reload_handler))
        .layer(axum::middleware::from_fn(timeout_middleware))
        .layer(axum::middleware::from_fn_with_state(observability, observe))
        .with_state(state)
}

/// Everything the observability middleware needs, shared behind an `Arc`.
#[derive(Clone)]
struct Observability {
    /// Per-instance metrics registry.
    metrics: Arc<crate::metrics::Metrics>,
    /// Token-bucket limiter.
    limiter: Arc<RateLimiter>,
    /// Structured log destination.
    logger: Logger,
}

/// Liveness probe.
async fn healthz() -> &'static str {
    "ok"
}

/// Prometheus scrape endpoint, text exposition format 0.0.4.
///
/// Guarded like `POST /admin/reload`: when `BROWS_PRIV_ADMIN_TOKEN` is set the
/// scrape must present it (`Authorization: Bearer <token>`, or `X-Admin-Token`).
/// With no token configured the route answers `404` rather than `401`, so an
/// unconfigured deployment does not advertise an operational surface at all.
async fn metrics_handler(State(shared): State<Arc<ServerState>>, headers: HeaderMap) -> Response {
    let Some(expected) = shared.admin_token() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !token_matches(expected, presented_token(&headers)) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "admin token required".to_owned(),
                safety: SAFETY_STATEMENT,
            }),
        )
            .into_response();
    }
    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        shared.metrics().render(),
    )
        .into_response()
}

/// Validates the proximity parameters and builds the geo filter.
///
/// `lat`/`lon` come as a pair inside their ranges, `radius_km` needs the
/// pair and a sane positive value, and sorting by distance needs a
/// reference point. Non-numeric values never reach here: the
/// `Query<SearchParams>` rejection answers 400 first, exactly like a
/// non-numeric `k` or `age_years`.
fn geo_filter(
    lat: Option<f64>,
    lon: Option<f64>,
    radius_km: Option<f64>,
    sort: Option<SortParam>,
) -> Result<Option<search::GeoFilter>, &'static str> {
    let has_lat = lat.is_some();
    if has_lat != lon.is_some() {
        return Err("lat and lon must be given together");
    }
    if let Some(lat) = lat
        && (!lat.is_finite() || !(-90.0..=90.0).contains(&lat))
    {
        return Err("lat must be between -90 and 90");
    }
    if let Some(lon) = lon
        && (!lon.is_finite() || !(-180.0..=180.0).contains(&lon))
    {
        return Err("lon must be between -180 and 180");
    }
    if radius_km.is_some() && !has_lat {
        return Err("radius_km requires lat and lon");
    }
    if let Some(radius) = radius_km
        && (!radius.is_finite() || radius <= 0.0 || radius > MAX_RADIUS_KM)
    {
        return Err("radius_km must be greater than 0 and at most 20000");
    }
    if sort == Some(SortParam::Distance) && !has_lat {
        return Err("sort=distance requires lat and lon");
    }
    Ok(match (lat, lon) {
        (Some(lat), Some(lon)) => Some(search::GeoFilter::new(lat, lon, radius_km)),
        _ => None,
    })
}

/// Search handler: validates the query, then serves cached or fresh results.
///
/// The active index generation is cloned once at entry; the whole request,
/// including its cache use, runs against that snapshot. `sort` reorders the
/// returned pool after the cache (it never changes which documents are
/// retrieved), while `rerank`, `expand` and the geo filter change the pool
/// itself and are part of the cache key.
async fn search_handler(
    State(shared): State<Arc<ServerState>>,
    Query(params): Query<SearchParams>,
) -> Response {
    let state = shared.active();
    state.metrics.search_query();
    let attribute_filter = params.attribute_filter();
    let Some(query) = params.q else {
        return bad_request("q is required");
    };
    if query.trim().is_empty() {
        return bad_request("q must not be empty");
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return bad_request(&format!("q must be at most {MAX_QUERY_CHARS} characters"));
    }

    let geo = match geo_filter(params.lat, params.lon, params.radius_km, params.sort) {
        Ok(geo) => geo,
        Err(message) => return bad_request(message),
    };

    let rerank = params.rerank.is_some_and(Toggle::enabled);
    if rerank && state.reranker.is_none() {
        return bad_request(
            "rerank=on requires a loaded reranker model (set BROWS_PRIV_RERANK_MODEL)",
        );
    }
    let expand = params.expand.map(Toggle::enabled);
    let format = params.format.unwrap_or(FormatParam::Json);
    // Only the export formats lift the k cap; `format=json` keeps the normal
    // 100-result cap so a JSON response cannot return 1000 full result objects.
    let max_k = match format {
        FormatParam::Csv | FormatParam::Trec => MAX_EXPORT_K,
        FormatParam::Json => MAX_K,
    };
    let k = params.k.unwrap_or(DEFAULT_K).min(max_k);
    let key = CacheKey::new(&state.index_version, &query, k)
        .with_attribute_filter(attribute_filter.map(|(filter, _)| filter))
        .with_rerank(rerank)
        .with_expand(search::expand_enabled_with(expand))
        .with_geo(geo);
    let started = Instant::now();

    let results = if let Some(cached) = state.cache_get(&key) {
        state.metrics.cache_hit();
        cached
    } else {
        state.metrics.cache_miss();
        let options = search::SearchOptions {
            rerank,
            expand,
            geo,
        };
        match search::search_with_options(&state, &query, k, attribute_filter, options) {
            Ok(results) => {
                let results = Arc::new(results);
                state.cache_put(key, Arc::clone(&results));
                results
            }
            Err(search::SearchError::InvalidQuery(message)) => {
                return bad_request(&message);
            }
            Err(error) => return server_error(&error.to_string()),
        }
    };

    // Demand is counted here: after the query passed validation and after
    // either the cache or a fresh search produced results, so a cache hit
    // still counts demand while a rejected request does not. Only the bucket
    // index survives; the query text never reaches the registry.
    state.metrics.query_shape(query.split_whitespace().count());

    let results = match params.sort.unwrap_or_default() {
        SortParam::Relevance => results,
        sort => Arc::new(search::sort_results(
            &state,
            results.as_ref().clone(),
            sort.into(),
        )),
    };

    // "Did you mean" runs only on the zero-results path and only for the
    // JSON response: the cache stores results only, so the correction is
    // computed after the cache lookup (hit or miss) and never changes the
    // cache key. CSV/TREC exports are unchanged.
    let did_you_mean = if format == FormatParam::Json && results.is_empty() {
        crate::spell::did_you_mean(&state, &query)
    } else {
        None
    };

    let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match format {
        FormatParam::Json => Json(SearchResponse {
            results: SearchResults(results),
            took_ms,
            safety: SAFETY_STATEMENT,
            did_you_mean,
        })
        .into_response(),
        FormatParam::Csv => (
            [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
            export::csv(&results),
        )
            .into_response(),
        FormatParam::Trec => (
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            export::trec(&results, export::TREC_QID),
        )
            .into_response(),
    }
}

/// Match handler: caps the body size, parses the profile, then matches it.
///
/// The body is never logged or stored: the audit event carries counts and
/// timing only, and profile fields are redacted even in `Debug` output.
async fn match_handler(
    State(shared): State<Arc<ServerState>>,
    Extension(context): Extension<RequestContext>,
    body: Bytes,
) -> Response {
    let state = shared.active();
    // Operations counter: every attempt, including one rejected just below.
    state.metrics.match_request();
    if body.len() > matching::MAX_MATCH_BODY_BYTES {
        return bad_request(&format!(
            "request body must be at most {} bytes",
            matching::MAX_MATCH_BODY_BYTES
        ));
    }
    let Ok(request) = serde_json::from_slice::<matching::MatchRequest>(&body) else {
        return bad_request("request body must be JSON matching the match schema");
    };
    // A male profile cannot be pregnant. Reject the contradiction before the
    // match so an impossible profile never produces trials; the attempt is
    // still counted above, and the profile itself is not logged.
    if request.sex == Some(matching::SexInput::Male) && request.pregnant == Some(true) {
        return bad_request(
            "a profile cannot be both male and pregnant; change sex or clear pregnancy",
        );
    }
    match matching::run_match(&state, &request) {
        Ok(outcome) => {
            let response = &outcome.response;
            for (verdict, entries) in [
                ("likely_eligible", &response.likely_eligible),
                ("possibly_eligible", &response.possibly_eligible),
                ("likely_ineligible", &response.likely_ineligible),
            ] {
                for _ in entries {
                    state.metrics.match_verdict(verdict);
                }
            }
            context.logger.event(
                &LogEvent::info("match")
                    .route("/api/v1/match")
                    .status(200)
                    .took_ms(response.took_ms)
                    .request_id(&context.request_id)
                    .field_u64(
                        "trials",
                        u64::try_from(outcome.evaluated).unwrap_or(u64::MAX),
                    )
                    .field_u64("k", u64::try_from(outcome.k).unwrap_or(u64::MAX)),
            );
            // Demand is counted only in this success arm: a rejected body, an
            // oversized body or a failed match is not demand. Only the total
            // reaches the registry, never a field of the profile.
            state.metrics.match_success();
            Json(outcome.response).into_response()
        }
        Err(matching::MatchError::MissingSearchText) => {
            bad_request(matching::MISSING_SEARCH_TEXT_ERROR)
        }
        // Free text in the request (conditions, medications, notes) that
        // parses to no positive term or phrase (for example only `-placebo`
        // or `status:X`) cannot find candidate trials: reject as a bad
        // request, not a server error.
        Err(matching::MatchError::Search(search::SearchError::InvalidQuery(_))) => bad_request(
            "conditions, medications or notes must include at least one positive search term; filter-only or negated text cannot find candidate trials",
        ),
        Err(matching::MatchError::Search(error)) => server_error(&error.to_string()),
    }
}

/// Extraction handler: caps the body size and returns the fields recognised
/// in the notes.
///
/// The body is parsed and dropped within the request: notes are never logged
/// or stored, and the request type redacts them in `Debug` output.
async fn extract_handler(body: Bytes) -> Response {
    if body.len() > matching::MAX_MATCH_BODY_BYTES {
        return bad_request(&format!(
            "request body must be at most {} bytes",
            matching::MAX_MATCH_BODY_BYTES
        ));
    }
    let Ok(request) = serde_json::from_slice::<profile::ExtractRequest>(&body) else {
        return bad_request("request body must be JSON with a notes field");
    };
    Json(profile::ExtractResponse::new(&request.notes)).into_response()
}

/// Trial detail handler: the full normalized record plus the safety field.
async fn trial_handler(
    State(shared): State<Arc<ServerState>>,
    Path(nct_id): Path<String>,
) -> Response {
    let state = shared.active();
    let raw = match state.record(&nct_id) {
        Ok(Some(raw)) => raw,
        Ok(None) => return not_found(&format!("unknown trial: {nct_id}")),
        Err(error) => return server_error(&error.to_string()),
    };
    let response = match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(mut record)) => {
            record.insert(
                "safety".to_owned(),
                Value::String(SAFETY_STATEMENT.to_owned()),
            );
            record.insert(
                "eligible_criteria".to_owned(),
                serde_json::to_value(eligible_criteria(state.rules.get(&nct_id)))
                    .unwrap_or_else(|_| Value::Array(Vec::new())),
            );
            Json(Value::Object(record)).into_response()
        }
        Ok(other) => Json(other).into_response(),
        Err(error) => return server_error(&format!("stored record is not valid JSON: {error}")),
    };
    // Demand is counted only here, where the record was found and served, so
    // this is the 200 path: a 404 or a read/serialization error is not a view.
    // Only the total is recorded; the NCT id is not part of the registry.
    state.metrics.trial_view();
    response
}

/// FHIR export handler: the same stored record reshaped as a FHIR R4
/// `ResearchStudy` resource (see [`crate::fhir`]). The lookup, the 404
/// shape and the served-view counting mirror [`trial_handler`]; only the
/// body differs - a pretty-printed `application/fhir+json` document whose
/// safety statement rides in a `note` annotation, because a top-level
/// `safety` key would not be a valid FHIR element.
async fn trial_fhir_handler(
    State(shared): State<Arc<ServerState>>,
    Path(nct_id): Path<String>,
) -> Response {
    let state = shared.active();
    let raw = match state.record(&nct_id) {
        Ok(Some(raw)) => raw,
        Ok(None) => return not_found(&format!("unknown trial: {nct_id}")),
        Err(error) => return server_error(&error.to_string()),
    };
    let record: Value = match serde_json::from_str(&raw) {
        Ok(record) => record,
        Err(error) => return server_error(&format!("stored record is not valid JSON: {error}")),
    };
    let body = match serde_json::to_string_pretty(&crate::fhir::research_study(&record, &nct_id)) {
        Ok(body) => body,
        Err(error) => return server_error(&error.to_string()),
    };
    // Same demand accounting as the trial detail endpoint: only a served
    // record counts as a view.
    state.metrics.trial_view();
    (
        [(header::CONTENT_TYPE, crate::fhir::FHIR_CONTENT_TYPE)],
        body,
    )
        .into_response()
}

/// Stats handler: counts, index version, snapshot date, segment count, the
/// latency summary of the request-duration histogram, the aggregate query
/// shape of successful searches and the aggregate demand events.
///
/// `query_shapes` and `events` are deliberately surveillance-free: fixed
/// counters and two totals, with no query text, IP address, profile, NCT id or
/// per-user identifier anywhere in the response or the registry behind it.
/// Counts last for the life of the process and reset on restart.
async fn stats_handler(State(shared): State<Arc<ServerState>>) -> Json<StatsResponse> {
    let state = shared.active();
    Json(StatsResponse {
        documents: state.document_count(),
        index_version: state.index_version.clone(),
        snapshot_date: state.snapshot_date.clone(),
        terms: state.term_count,
        segments: state.segments.len(),
        latency: state.metrics.latency_snapshot().into(),
        query_shapes: state.metrics.query_shape_snapshot().into(),
        // Aggregate demand proxies, not user tracking: two process-lifetime
        // totals of successful trial views and match requests. No per-trial
        // or per-profile data is retained, and the numbers cannot be broken
        // down by trial, profile, user or IP address.
        events: state.metrics.demand_snapshot().into(),
        safety: SAFETY_STATEMENT,
    })
}

/// Suggest handler: prefix-completes over the term and concept dictionaries.
///
/// A missing concept dictionary is not an error: concept suggestions are
/// simply absent and index terms are still returned.
async fn suggest_handler(
    State(shared): State<Arc<ServerState>>,
    Query(params): Query<SuggestParams>,
) -> Json<SuggestResponse> {
    let state = shared.active();
    let started = Instant::now();
    let suggestions = suggest::suggest(
        &state,
        params.q.as_deref().unwrap_or_default(),
        params.limit.unwrap_or(suggest::DEFAULT_LIMIT),
    );
    let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Json(SuggestResponse {
        suggestions,
        took_ms,
        safety: SAFETY_STATEMENT,
    })
}

/// Admin handler: loads the index version named by the pointer file and
/// swaps it in atomically.
///
/// Disabled unless `BROWS_PRIV_ADMIN_TOKEN` is set. The token is accepted as
/// `Authorization: Bearer <token>` or `X-Admin-Token: <token>`. A failed load
/// answers 500 and the previous index keeps serving.
async fn reload_handler(State(shared): State<Arc<ServerState>>, headers: HeaderMap) -> Response {
    let Some(expected) = shared.admin_token() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse {
                error: format!(
                    "admin reload is not configured (set {})",
                    crate::swap::ADMIN_TOKEN_ENV
                ),
                safety: SAFETY_STATEMENT,
            }),
        )
            .into_response();
    };
    if !token_matches(expected, presented_token(&headers)) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "admin token required".to_owned(),
                safety: SAFETY_STATEMENT,
            }),
        )
            .into_response();
    }

    let reloading = Arc::clone(&shared);
    match tokio::task::spawn_blocking(move || reloading.reload()).await {
        Ok(Ok(outcome)) => Json(ReloadResponse {
            previous_version: outcome.previous_version,
            index_version: outcome.index_version,
            index_dir: outcome.index_dir.display().to_string(),
            generation: outcome.generation,
            took_ms: outcome.took_ms,
            safety: SAFETY_STATEMENT,
        })
        .into_response(),
        Ok(Err(error)) => server_error(&format!(
            "reload failed, still serving {}: {error}",
            shared.index_version()
        )),
        Err(error) => server_error(&format!("reload task failed: {error}")),
    }
}

/// Admin token presented in the request headers, if any.
fn presented_token(headers: &HeaderMap) -> Option<&str> {
    if let Some(value) = headers
        .get("x-admin-token")
        .and_then(|value| value.to_str().ok())
    {
        return Some(value.trim());
    }
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("bearer "))
        })
        .map(str::trim)
}

/// Compares an expected token with the presented one without short-circuiting
/// on the first mismatching byte.
fn token_matches(expected: &str, presented: Option<&str>) -> bool {
    let Some(presented) = presented else {
        return false;
    };
    let expected = expected.as_bytes();
    let presented = presented.as_bytes();
    let mut difference = u8::from(expected.len() != presented.len());
    for (index, byte) in expected.iter().enumerate() {
        difference |= byte ^ presented.get(index).copied().unwrap_or(0);
    }
    difference == 0
}

/// Process-wide request counter, used when the client sends no valid
/// `X-Request-Id`.
static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Maximum accepted length of a client-supplied request ID, in characters.
const MAX_REQUEST_ID_CHARS: usize = 64;

/// Middleware: rate limit, then record metrics and one JSON access log line.
///
/// The log line carries the matched route pattern (never the raw path or the
/// peer address), the status, the duration and the request ID - never query
/// text, profile text or any other user input.
///
/// The rate-limit bucket key comes from [`RateLimiter::client_key`]: the peer
/// address by default, or the `CloudFront-Viewer-Address` viewer IP when
/// trusted-proxy mode is enabled. `X-Forwarded-For` is never trusted.
async fn observe(
    State(observability): State<Arc<Observability>>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let route = request.extensions().get::<MatchedPath>().map_or_else(
        || "unmatched".to_owned(),
        |matched| matched.as_str().to_owned(),
    );
    let request_id = request_id(&request);
    let _ = request.extensions_mut().insert(RequestContext {
        request_id: request_id.clone(),
        logger: observability.logger.clone(),
    });

    if !is_exempt(&route)
        && let RateDecision::Limited { retry_after } = observability.limiter.check(
            observability
                .limiter
                .client_key(peer_ip(&request), request.headers()),
        )
    {
        let elapsed = started.elapsed();
        observability.metrics.rate_limited();
        observability.metrics.observe_request(
            &route,
            StatusCode::TOO_MANY_REQUESTS.as_u16(),
            elapsed,
        );
        observability.logger.event(
            &LogEvent::warn("request")
                .route(&route)
                .status(StatusCode::TOO_MANY_REQUESTS.as_u16())
                .took_ms(elapsed_ms(elapsed))
                .request_id(&request_id),
        );
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, format!("{retry_after:.0}"))],
            Json(ErrorResponse {
                error: "rate limit exceeded; retry later".to_owned(),
                safety: SAFETY_STATEMENT,
            }),
        )
            .into_response();
    }

    let response = next.run(request).await;
    let elapsed = started.elapsed();
    let status = response.status().as_u16();
    observability
        .metrics
        .observe_request(&route, status, elapsed);
    observability.logger.event(
        &LogEvent::info("request")
            .route(&route)
            .status(status)
            .took_ms(elapsed_ms(elapsed))
            .request_id(&request_id),
    );
    response
}

/// Probes and the metrics scrape are not rate limited: a limited Prometheus
/// scrape or health check would page the operator and blind the dashboard.
fn is_exempt(route: &str) -> bool {
    matches!(route, "/healthz" | "/metrics")
}

/// Direct peer address, or the unspecified address when connect info is
/// absent (in-process tests). Never a forwarded header, which a client
/// controls; the address is used as a bucket key and never logged.
///
/// This is only the peer half of the key: the limiter turns it into the final
/// key via [`RateLimiter::client_key`], which in trusted-proxy mode
/// (`BROWS_PRIV_TRUSTED_PROXY`) prefers the CloudFront-set
/// `CloudFront-Viewer-Address` viewer IP and falls back to this peer address.
/// `X-Forwarded-For` is never consulted.
fn peer_ip(request: &Request) -> IpAddr {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |connect| connect.0.ip())
}

/// Correlation ID: a sane `X-Request-Id` header, else the process counter.
fn request_id(request: &Request) -> String {
    let from_header = request
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(MAX_REQUEST_ID_CHARS).collect::<String>());
    from_header.unwrap_or_else(|| REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed).to_string())
}

/// Elapsed milliseconds, saturating.
fn elapsed_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Global timeout middleware: answers 504 when a request exceeds
/// [`REQUEST_TIMEOUT`], or [`ADMIN_RELOAD_TIMEOUT`] for the admin reload.
async fn timeout_middleware(request: Request, next: Next) -> Response {
    let limit = if request.uri().path() == "/admin/reload" {
        ADMIN_RELOAD_TIMEOUT
    } else {
        REQUEST_TIMEOUT
    };
    match tokio::time::timeout(limit, next.run(request)).await {
        Ok(response) => response,
        Err(_) => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(ErrorResponse {
                error: "request timed out".to_owned(),
                safety: SAFETY_STATEMENT,
            }),
        )
            .into_response(),
    }
}

/// 400 response with the safety statement.
fn bad_request(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse {
            error: message.to_owned(),
            safety: SAFETY_STATEMENT,
        }),
    )
        .into_response()
}

/// 404 response with the safety statement.
fn not_found(message: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorResponse {
            error: message.to_owned(),
            safety: SAFETY_STATEMENT,
        }),
    )
        .into_response()
}

/// 500 response with the safety statement.
fn server_error(message: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: message.to_owned(),
            safety: SAFETY_STATEMENT,
        }),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use axum::Router;
    use axum::body::Body;
    use axum::http::{HeaderMap, Request, StatusCode, header};
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::{ServerConfig, router, router_with_config};
    use crate::fixtures::{
        TEST_ADMIN_TOKEN, TEST_MODEL, state_from_docs, state_from_docs_and_rules,
        state_from_docs_reranked, swap_fixture, test_state, tiny_docs, tiny_rules,
    };
    use crate::logging::LogBuffer;
    use crate::matching::{self, MatchRequest};
    use crate::rate_limit::RateLimiter;
    use crate::records::{Mode, RecordStoreBuilder};
    use crate::state::AppState;
    use crate::swap::ServerState;

    /// Wraps a loaded index as the shared server state the router serves.
    fn server(state: Arc<AppState>) -> Arc<ServerState> {
        Arc::new(ServerState::new(state, None, None))
    }

    /// Same, with the admin token set: `/metrics` becomes scrapeable.
    fn server_with_token(state: Arc<AppState>) -> Arc<ServerState> {
        Arc::new(ServerState::new(
            state,
            None,
            Some(TEST_ADMIN_TOKEN.to_owned()),
        ))
    }

    /// Scrapes `/metrics` with the fixture admin token.
    async fn scrape(app: &Router) -> (StatusCode, HeaderMap, String) {
        let authorization = format!("Bearer {TEST_ADMIN_TOKEN}");
        get_response(
            app,
            "/metrics",
            Some(("authorization", authorization.as_str())),
        )
        .await
    }

    async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (
            status,
            String::from_utf8(bytes.to_vec()).expect("utf-8 body"),
        )
    }

    async fn post_json(app: &Router, uri: &str, body: &str) -> (StatusCode, String) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_owned()))
                    .expect("request"),
            )
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (
            status,
            String::from_utf8(bytes.to_vec()).expect("utf-8 body"),
        )
    }

    /// POST with one extra header and an empty body.
    async fn post_with_header(
        app: &Router,
        uri: &str,
        name: &str,
        value: &str,
    ) -> (StatusCode, String) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header(name, value)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (
            status,
            String::from_utf8(bytes.to_vec()).expect("utf-8 body"),
        )
    }

    /// POST with raw bytes and an optional extra header; returns status and
    /// body.
    async fn post_raw(
        app: &Router,
        uri: &str,
        body: Vec<u8>,
        header: Option<(&str, &str)>,
    ) -> (StatusCode, String) {
        let mut builder = Request::builder().method("POST").uri(uri);
        if let Some((name, value)) = header {
            builder = builder.header(name, value);
        }
        let response = app
            .clone()
            .oneshot(builder.body(Body::from(body)).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    /// GET with an optional extra header; returns status, headers and body.
    async fn get_response(
        app: &Router,
        uri: &str,
        header: Option<(&str, &str)>,
    ) -> (StatusCode, HeaderMap, String) {
        let mut builder = Request::builder().uri(uri);
        if let Some((name, value)) = header {
            builder = builder.header(name, value);
        }
        let response = app
            .clone()
            .oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (
            status,
            headers,
            String::from_utf8(bytes.to_vec()).expect("utf-8 body"),
        )
    }

    /// Every file under `root` with its size.
    fn files_under(root: &Path) -> BTreeMap<PathBuf, u64> {
        fn walk(dir: &Path, files: &mut BTreeMap<PathBuf, u64>) {
            for entry in std::fs::read_dir(dir).expect("directory") {
                let entry = entry.expect("entry");
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, files);
                } else {
                    files.insert(path.clone(), entry.metadata().expect("metadata").len());
                }
            }
        }
        let mut files = BTreeMap::new();
        walk(root, &mut files);
        files
    }

    #[tokio::test]
    async fn search_returns_results_and_safety() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let (status, body) = get(&app, "/api/v1/search?q=breast%20cancer").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("NCT00000001"), "{body}");
        assert!(body.contains("\"safety\""), "{body}");
        assert!(body.contains("\"explanation\""), "{body}");
    }

    #[tokio::test]
    async fn search_results_carry_a_structured_brief() {
        let mut docs = tiny_docs();
        docs[1]["start_date"] = serde_json::json!("2019-08-26");
        docs[1]["completion_date"] = serde_json::json!("2021-07-30");
        docs[1]["study_type"] = serde_json::json!("INTERVENTIONAL");
        docs[1]["enrollment"] = serde_json::json!(24);
        docs[1]["sex"] = serde_json::json!("ALL");
        docs[1]["healthy_volunteers"] = serde_json::json!(false);
        docs[1]["outcomes"] = serde_json::json!([
            {"kind": "primary", "measure": "Change in HbA1c"},
            {"kind": "secondary", "measure": "Change in weight"}
        ]);
        let mut rules = tiny_rules();
        rules[1]["criteria"][0]["confidence"] = serde_json::json!(0.4);
        let (_dir, state) = state_from_docs_and_rules(&docs, &rules);
        let app = router(server(state));
        let (status, body) = get(&app, "/api/v1/search?q=diabetes").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("search JSON");
        let result = value["results"]
            .as_array()
            .expect("results array")
            .iter()
            .find(|result| result["nct_id"] == "NCT00000002")
            .expect("NCT00000002 returned");
        let brief = &result["brief"];
        assert_eq!(brief["status"], "COMPLETED");
        assert_eq!(brief["start_date"], "2019-08-26");
        assert_eq!(brief["completion_date"], "2021-07-30");
        assert_eq!(brief["study_type"], "INTERVENTIONAL");
        assert_eq!(brief["enrollment"], 24);
        assert_eq!(brief["countries"], serde_json::json!(["Canada"]));
        assert_eq!(brief["conditions"], serde_json::json!(["Diabetes"]));
        assert_eq!(
            brief["interventions"],
            serde_json::json!([{"name": "Metformin", "type": "DRUG"}])
        );
        assert_eq!(brief["summary"], "Metformin in type 2 diabetes.");
        assert_eq!(
            brief["criteria"],
            serde_json::json!({"inclusion": 1, "exclusion": 1, "low_confidence": 1})
        );
        assert_eq!(brief["sex"], "ALL");
        assert_eq!(brief["healthy_volunteers"], false);
        assert_eq!(
            brief["primary_outcomes"],
            serde_json::json!(["Change in HbA1c"])
        );
    }

    #[tokio::test]
    async fn search_reports_a_null_brief_when_the_record_cannot_be_read() {
        let (dir, mut state) = state_from_docs(&tiny_docs());
        let empty_store = RecordStoreBuilder::new(&dir.path().join("empty-store"), Mode::Indexed)
            .expect("empty record store")
            .finish()
            .expect("sealed record store");
        Arc::get_mut(&mut state).expect("unique state").records = empty_store;

        let app = router(server(state));
        let (status, body) = get(&app, "/api/v1/search?q=breast").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("search JSON");
        let results = value["results"].as_array().expect("results array");
        assert!(!results.is_empty(), "{body}");
        for result in results {
            assert!(result["brief"].is_null(), "{body}");
            assert_eq!(result["snippet"], "", "{body}");
        }
    }

    #[tokio::test]
    async fn match_entries_carry_a_structured_brief() {
        let mut docs = tiny_docs();
        docs[0]["start_date"] = serde_json::json!("2020-01-02");
        let (_dir, state) = state_from_docs(&docs);
        let app = router(server(state));
        let body = serde_json::json!({
            "nct_ids": ["NCT00000001"],
            "age_years": 45,
            "sex": "female",
            "conditions": ["breast cancer"],
        })
        .to_string();
        let (status, body) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("match JSON");
        let entry = value["likely_eligible"]
            .as_array()
            .expect("group array")
            .iter()
            .find(|entry| entry["nct_id"] == "NCT00000001")
            .expect("NCT00000001 evaluated");
        assert_eq!(entry["brief"]["status"], "RECRUITING");
        assert_eq!(entry["brief"]["start_date"], "2020-01-02");
        assert_eq!(
            entry["brief"]["conditions"],
            serde_json::json!(["Breast Cancer"])
        );
    }

    #[tokio::test]
    async fn suggest_returns_index_terms_and_safety() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let (status, body) = get(&app, "/api/v1/suggest?q=bre").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON body");
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);
        assert!(value["took_ms"].is_u64(), "{body}");
        let suggestions = value["suggestions"].as_array().expect("suggestions array");
        assert!(!suggestions.is_empty(), "{body}");
        assert!(
            suggestions.iter().any(|item| item["term"] == "breast"
                && item["source"] == "index"
                && item["doc_freq"].is_u64()),
            "{body}"
        );

        let (status, body) = get(&app, "/api/v1/suggest?q=bre&limit=1").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON body");
        assert_eq!(value["suggestions"].as_array().expect("array").len(), 1);
    }

    #[tokio::test]
    async fn suggest_short_prefix_is_ok_and_empty() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let (status, body) = get(&app, "/api/v1/suggest?q=a").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON body");
        assert_eq!(value["suggestions"], serde_json::json!([]));
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);
    }

    #[tokio::test]
    async fn search_rejects_missing_empty_and_overlong_queries() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, _) = get(&app, "/api/v1/search").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = get(&app, "/api/v1/search?q=").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let long = "a".repeat(super::MAX_QUERY_CHARS + 1);
        let (status, _) = get(&app, &format!("/api/v1/search?q={long}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn search_filters_by_age_and_sex() {
        let docs = vec![
            serde_json::json!({"nct_id": "NCT00000001", "brief_title": "breast cancer young female",
                "status": "RECRUITING", "sex": "FEMALE", "min_age": 18 * 365, "max_age": 45 * 365}),
            serde_json::json!({"nct_id": "NCT00000002", "brief_title": "breast cancer older open",
                "status": "RECRUITING", "sex": "ALL", "min_age": 18 * 365}),
            serde_json::json!({"nct_id": "NCT00000003", "brief_title": "breast cancer male",
                "status": "RECRUITING", "sex": "MALE", "min_age": 18 * 365}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let app = router(server(Arc::clone(&state)));

        // Age inside every window, then past the closed one.
        let (status, body) = get(&app, "/api/v1/search?q=breast&age_years=30").await;
        assert_eq!(status, StatusCode::OK);
        for nct in ["NCT00000001", "NCT00000002", "NCT00000003"] {
            assert!(body.contains(nct), "{body}");
        }
        let (status, body) = get(&app, "/api/v1/search?q=breast&age_years=50").await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("NCT00000001"), "{body}");
        assert!(body.contains("NCT00000002"), "open max age, {body}");
        assert!(body.contains("NCT00000003"), "{body}");

        // Sex: female and male trials, open trials, and non-binary searchers.
        let (_, body) = get(&app, "/api/v1/search?q=breast&sex=female").await;
        assert!(
            body.contains("NCT00000001") && body.contains("NCT00000002"),
            "{body}"
        );
        assert!(!body.contains("NCT00000003"), "{body}");
        let (_, body) = get(&app, "/api/v1/search?q=breast&sex=other").await;
        assert!(
            !body.contains("NCT00000001") && !body.contains("NCT00000003"),
            "{body}"
        );
        assert!(body.contains("NCT00000002"), "{body}");

        // Filters are part of the cache key: same q and k, different filter.
        let (_, _) = get(&app, "/api/v1/search?q=breast&age_years=30").await;
        assert_eq!(state.cache_len(), 4, "four distinct filter keys, one hit");
    }

    #[tokio::test]
    async fn search_rejects_invalid_age_and_sex() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, _) = get(&app, "/api/v1/search?q=breast&sex=banana").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = get(&app, "/api/v1/search?q=breast&age_years=300").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = get(&app, "/api/v1/search?q=breast&age_years=abc").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn search_validates_rerank_expand_sort_and_format() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        // rerank=on needs a loaded model; this fixture has none.
        let (status, body) = get(&app, "/api/v1/search?q=breast&rerank=on").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("reranker"), "{body}");

        // Unknown values are rejected by the query extractor.
        for value in ["banana", "ON", "1"] {
            for name in ["rerank", "expand", "sort", "format"] {
                let (status, _) =
                    get(&app, &format!("/api/v1/search?q=breast&{name}={value}")).await;
                assert_eq!(status, StatusCode::BAD_REQUEST, "{name}={value}");
            }
        }

        for uri in [
            "/api/v1/search?q=breast&rerank=off",
            "/api/v1/search?q=breast&expand=on",
            "/api/v1/search?q=breast&expand=off",
            "/api/v1/search?q=breast&sort=relevance",
            "/api/v1/search?q=breast&sort=start_date",
            "/api/v1/search?q=breast&sort=enrollment",
            "/api/v1/search?q=breast&format=json",
            "/api/v1/search?q=breast&format=csv",
            "/api/v1/search?q=breast&format=trec",
        ] {
            let (status, _) = get(&app, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
        }
    }

    #[tokio::test]
    async fn zero_result_typo_search_offers_did_you_mean() {
        // The tiny fixture carries `breast` in two trials, meeting the
        // candidate minimum document frequency of 2.
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/search?q=breasr").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["results"], serde_json::json!([]), "{body}");
        assert_eq!(
            value["did_you_mean"]["corrected_query"],
            serde_json::json!("breast"),
            "{body}"
        );
        assert_eq!(
            value["did_you_mean"]["corrections"],
            serde_json::json!([{"from": "breasr", "to": "breast", "distance": 1, "doc_freq": 2}]),
            "{body}"
        );

        // A second identical request (served from the result cache) gets
        // the same correction: it is computed after the cache, not stored.
        let (status, cached) = get(&app, "/api/v1/search?q=breasr").await;
        assert_eq!(status, StatusCode::OK, "{cached}");
        let cached: serde_json::Value = serde_json::from_str(&cached).expect("JSON");
        assert_eq!(cached["results"], serde_json::json!([]), "{cached}");
        assert_eq!(
            cached["did_you_mean"]["corrected_query"],
            serde_json::json!("breast"),
            "{cached}"
        );

        // A clean query with results never carries the field.
        let (status, body) = get(&app, "/api/v1/search?q=breast").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert!(
            value["results"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty()),
            "{body}"
        );
        assert!(value.get("did_you_mean").is_none(), "{body}");

        // The export formats carry no correction either.
        let (status, body) = get(&app, "/api/v1/search?q=breasr&format=csv").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(!body.contains("did_you_mean"), "{body}");
    }

    #[tokio::test]
    async fn search_reranks_when_a_model_is_loaded() {
        let (_dir, state) = state_from_docs_reranked(&tiny_docs(), TEST_MODEL);
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/search?q=breast%20cancer&rerank=on").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.contains("\"reranker\""), "{body}");
        assert!(body.contains("\"top_features\""), "{body}");
        assert!(body.contains("\"score\""), "{body}");

        // The same request without rerank keeps the plain explanation.
        let (status, body) = get(&app, "/api/v1/search?q=breast%20cancer").await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("\"reranker\""), "{body}");
    }

    #[tokio::test]
    async fn search_sorts_the_returned_pool_by_attribute() {
        let docs = vec![
            serde_json::json!({"nct_id": "NCT00000001", "brief_title": "breast cancer",
                "start_date": "2020-01-01", "enrollment": 10}),
            serde_json::json!({"nct_id": "NCT00000002", "brief_title": "breast cancer",
                "start_date": "2024-06-01", "enrollment": 300}),
            serde_json::json!({"nct_id": "NCT00000003", "brief_title": "breast cancer"}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let app = router(server(state));

        let ids = |body: &str| -> Vec<String> {
            let value: serde_json::Value = serde_json::from_str(body).expect("JSON");
            value["results"]
                .as_array()
                .expect("results")
                .iter()
                .map(|result| result["nct_id"].as_str().expect("id").to_owned())
                .collect()
        };
        let (_, body) = get(&app, "/api/v1/search?q=breast%20cancer&sort=start_date").await;
        assert_eq!(
            ids(&body),
            ["NCT00000002", "NCT00000001", "NCT00000003"],
            "newest first, missing date last"
        );
        let (_, body) = get(&app, "/api/v1/search?q=breast%20cancer&sort=enrollment").await;
        assert_eq!(
            ids(&body),
            ["NCT00000002", "NCT00000001", "NCT00000003"],
            "largest first, missing enrollment last"
        );
        let (_, body) = get(&app, "/api/v1/search?q=breast%20cancer").await;
        assert_eq!(
            ids(&body),
            ["NCT00000001", "NCT00000002", "NCT00000003"],
            "equal scores tie-break by document id"
        );
    }

    #[tokio::test]
    async fn search_exports_csv_and_trec() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/search?q=breast&format=csv").await;
        assert_eq!(status, StatusCode::OK);
        let mut lines = body.lines();
        assert_eq!(
            lines.next(),
            Some("nct_id,title,status,phase,score,snippet")
        );
        let rows: Vec<&str> = lines.collect();
        assert_eq!(rows.len(), 2, "{body}");
        assert!(rows.iter().all(|row| row.starts_with("NCT")), "{body}");

        let (status, body) = get(&app, "/api/v1/search?q=breast&format=trec").await;
        assert_eq!(status, StatusCode::OK);
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines.len(), 2, "{body}");
        for (position, line) in lines.iter().enumerate() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(parts.len(), 6, "{line}");
            assert_eq!(parts[0], "q");
            assert_eq!(parts[1], "Q0");
            assert!(parts[2].starts_with("NCT"), "{line}");
            assert_eq!(parts[3], (position + 1).to_string());
            assert!(parts[4].parse::<f64>().is_ok(), "{line}");
            assert_eq!(parts[5], "browspriv");
        }
    }

    #[tokio::test]
    async fn export_k_is_capped_at_one_thousand() {
        let docs = (0..150)
            .map(|i| {
                serde_json::json!({"nct_id": format!("NCT{i:08}"), "brief_title": "cancer study"})
            })
            .collect::<Vec<_>>();
        let (_dir, state) = state_from_docs(&docs);
        let app = router(server(state));

        // Without a format the standard cap (100) still applies.
        let (_, body) = get(&app, "/api/v1/search?q=cancer&k=150").await;
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(value["results"].as_array().expect("results").len(), 100);

        // An explicit format lifts it to 1000.
        let (_, body) = get(&app, "/api/v1/search?q=cancer&k=150&format=trec").await;
        assert_eq!(body.lines().count(), 150);
        let (_, body) = get(&app, "/api/v1/search?q=cancer&k=5000&format=csv").await;
        assert_eq!(body.lines().count(), 151, "header plus 150 results");
    }

    #[tokio::test]
    async fn trial_detail_returns_the_record_or_404() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/trial/NCT00000002").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Diabetes metformin response"), "{body}");
        assert!(body.contains("\"safety\""), "{body}");

        let (status, _) = get(&app, "/api/v1/trial/NCT99999999").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn trial_detail_passes_through_references_identifiers() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        // Stored `references` are identifiers only and pass through the
        // handler unchanged: values and order preserved, `type: null` kept.
        let (status, body) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("trial JSON");
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);
        assert_eq!(
            value["references"],
            serde_json::json!([
                {"pmid": "28967708", "type": "BACKGROUND"},
                {"pmid": "36778595", "type": "RESULT"},
                {"pmid": "12345678", "type": null},
            ])
        );

        // A trial stored without `references` stays valid and returns none.
        let (status, body) = get(&app, "/api/v1/trial/NCT00000002").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("trial JSON");
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);
        assert!(value.get("references").is_none(), "{body}");
    }

    #[tokio::test]
    async fn trial_fhir_export_serves_a_research_study_or_404() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, headers, body) =
            get_response(&app, "/api/v1/trial/NCT00000001/fhir", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some(crate::fhir::FHIR_CONTENT_TYPE)
        );
        let study: serde_json::Value = serde_json::from_str(&body).expect("FHIR JSON");
        assert_eq!(study["resourceType"], "ResearchStudy");
        assert_eq!(study["id"], "NCT00000001");
        assert_eq!(
            study["identifier"],
            serde_json::json!([{"system": "https://clinicaltrials.gov", "value": "NCT00000001"}])
        );
        assert_eq!(study["title"], "Breast cancer chemotherapy trial");
        // Fixture status RECRUITING / phase PHASE2 map onto the R4 codes.
        assert_eq!(study["status"], "active");
        assert_eq!(study["phase"]["coding"][0]["code"], "phase-2");
        assert_eq!(
            study["condition"],
            serde_json::json!([{"text": "Breast Cancer"}])
        );
        let notes = study["note"].as_array().expect("notes");
        assert!(notes.iter().any(|note| {
            note["text"]
                .as_str()
                .is_some_and(|text| text.contains(crate::SAFETY_STATEMENT))
        }));
        // A FHIR body has no top-level safety key (not an R4 element).
        assert!(study.get("safety").is_none(), "{body}");

        // Unknown id: the same JSON error shape as the trial endpoint.
        let (status, _, body) = get_response(&app, "/api/v1/trial/NCT99999999/fhir", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let error: serde_json::Value = serde_json::from_str(&body).expect("error JSON");
        assert_eq!(error["error"], "unknown trial: NCT99999999");
        assert_eq!(error["safety"], crate::SAFETY_STATEMENT);
    }

    #[tokio::test]
    async fn trial_detail_lists_the_parsed_criteria() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("trial JSON");
        let criteria = value["eligible_criteria"]
            .as_array()
            .expect("criteria array");
        assert_eq!(criteria.len(), 3);
        let first = &criteria[0];
        assert_eq!(first["id"], 0);
        assert_eq!(first["polarity"], "inclusion");
        assert_eq!(first["kind"], "age");
        assert_eq!(first["confidence"], 1.0);
        assert_eq!(first["text"], "Age 18 years or older");
        assert_eq!(first["span"], serde_json::json!([0, 21]));
        assert_eq!(criteria[2]["polarity"], "exclusion");
        assert_eq!(criteria[2]["kind"], "pregnancy");
    }

    #[tokio::test]
    async fn trial_detail_criteria_are_sorted_by_span_start() {
        let rules = vec![serde_json::json!({
            "trial_nct": "NCT00000001",
            "criteria": [
                {"id": 2, "polarity": "exclusion", "kind": "pregnancy", "span": [20, 30], "text": "later"},
                {"id": 1, "polarity": "inclusion", "kind": "age", "span": [0, 10], "text": "first"},
            ],
        })];
        let (_dir, state) = state_from_docs_and_rules(&tiny_docs(), &rules);
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("trial JSON");
        let ids: Vec<u64> = value["eligible_criteria"]
            .as_array()
            .expect("criteria array")
            .iter()
            .map(|criterion| criterion["id"].as_u64().expect("id"))
            .collect();
        assert_eq!(ids, vec![1, 2]);
    }

    #[tokio::test]
    async fn trial_detail_has_empty_criteria_without_rules() {
        let (_dir, state) = state_from_docs_and_rules(&tiny_docs(), &[]);
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("trial JSON");
        assert_eq!(value["eligible_criteria"], serde_json::json!([]));
    }

    #[test]
    fn eligible_criteria_are_sorted_and_capped() {
        use browspriv_eligibility::{Criterion, CriterionKind, Polarity, RuleSet};

        let mut rules = RuleSet::new("NCT00000001");
        for id in 0..u32::try_from(super::MAX_ELIGIBLE_CRITERIA).expect("fits") + 5 {
            let mut criterion = Criterion::new(
                id,
                Polarity::Inclusion,
                CriterionKind::Other,
                format!("criterion {id}"),
            );
            // Descending span starts: the last pushed criterion sorts first.
            criterion.span = (u32::MAX - id, u32::MAX);
            rules.criteria.push(criterion);
        }

        let listed = super::eligible_criteria(Some(&rules));
        assert_eq!(listed.len(), super::MAX_ELIGIBLE_CRITERIA);
        assert!(
            listed
                .windows(2)
                .all(|pair| pair[0].span[0] <= pair[1].span[0]),
            "criteria must be sorted by span start"
        );
        // The 500 lowest span starts survive: ids 504 down to 5.
        assert_eq!(listed[0].id, 504);
        assert_eq!(listed[499].id, 5);

        assert!(super::eligible_criteria(None).is_empty());
    }

    #[tokio::test]
    async fn stats_and_health() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"documents\":3"), "{body}");
        assert!(body.contains("\"segments\""), "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        let latency = &value["latency"];
        assert_eq!(latency["count"], 0);
        assert_eq!(latency["p50_ms"], 0.0);
        assert_eq!(latency["p95_ms"], 0.0);
        assert_eq!(latency["p99_ms"], 0.0);
        let buckets = latency["buckets"].as_array().expect("buckets");
        assert_eq!(buckets.len(), 8);
        assert!(buckets.iter().all(|bucket| bucket[1] == 0), "{latency}");

        let (status, body) = get(&app, "/healthz").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "ok");
    }

    #[tokio::test]
    async fn stats_reports_the_latency_summary_of_served_requests() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, _) = get(&app, "/api/v1/search?q=breast%20cancer").await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = get(&app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        let latency = &value["latency"];
        assert_eq!(latency["count"], 1, "{latency}");
        assert!(latency["p50_ms"].as_f64().expect("p50") > 0.0, "{latency}");
        let cumulative: Vec<u64> = latency["buckets"]
            .as_array()
            .expect("buckets")
            .iter()
            .map(|bucket| bucket[1].as_u64().expect("count"))
            .collect();
        assert_eq!(cumulative.len(), 8);
        assert!(
            cumulative.windows(2).all(|pair| pair[0] <= pair[1]),
            "{cumulative:?}"
        );
    }

    /// `query_shapes` from `/api/v1/stats`: labels, counts and total.
    async fn query_shapes(app: &Router) -> (Vec<String>, Vec<u64>, u64) {
        let (status, body) = get(app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        let shapes = &value["query_shapes"];
        let buckets = shapes["buckets"].as_array().expect("buckets array");
        let labels = buckets
            .iter()
            .map(|bucket| bucket["label"].as_str().expect("label").to_owned())
            .collect();
        let counts = buckets
            .iter()
            .map(|bucket| bucket["count"].as_u64().expect("count"))
            .collect();
        (labels, counts, shapes["total"].as_u64().expect("total"))
    }

    #[tokio::test]
    async fn stats_counts_search_demand_by_query_length() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        // One, two, five and twenty whitespace-delimited terms.
        let cases = [
            ("breast", 1_usize),
            ("breast cancer", 2),
            ("breast cancer trial phase three", 5),
            (
                "breast cancer trial phase three randomized double blind placebo \
                 controlled study of a new treatment for adults with advanced disease",
                20,
            ),
        ];
        for (query, terms) in cases {
            assert_eq!(query.split_whitespace().count(), terms, "{query}");
            let uri = format!("/api/v1/search?q={}", query.replace(' ', "%20"));
            let (status, body) = get(&app, &uri).await;
            assert_eq!(status, StatusCode::OK, "{query}: {body}");
        }

        let (labels, counts, total) = query_shapes(&app).await;
        assert_eq!(labels, ["1", "2", "3-4", "5-8", "9-16", "17+"]);
        // 1 and 2 terms, nothing in 3-4, the 5-term query, nothing in 9-16,
        // and the 20-term query in the open-ended bucket.
        assert_eq!(counts, vec![1, 1, 0, 1, 0, 1]);
        assert_eq!(total, 4);
        assert_eq!(counts.iter().sum::<u64>(), total);
    }

    #[tokio::test]
    async fn cached_searches_still_count_query_shape_demand() {
        let (_dir, state) = test_state();
        let app = router(server(Arc::clone(&state)));

        for _ in 0..2 {
            let (status, _) = get(&app, "/api/v1/search?q=breast%20cancer").await;
            assert_eq!(status, StatusCode::OK);
        }
        assert_eq!(state.cache_len(), 1, "the second request is a cache hit");

        let (_, counts, total) = query_shapes(&app).await;
        assert_eq!(total, 2, "a cache hit is still demand");
        assert_eq!(counts, vec![0, 2, 0, 0, 0, 0]);
    }

    #[tokio::test]
    async fn rejected_searches_do_not_count_query_shape_demand() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        for uri in [
            "/api/v1/search",
            "/api/v1/search?q=",
            "/api/v1/search?q=%20%20",
            "/api/v1/search?q=breast&rerank=on",
        ] {
            let (status, body) = get(&app, uri).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
        }
        let long = "a".repeat(super::MAX_QUERY_CHARS + 1);
        let (status, _) = get(&app, &format!("/api/v1/search?q={long}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (labels, counts, total) = query_shapes(&app).await;
        assert_eq!(labels, ["1", "2", "3-4", "5-8", "9-16", "17+"]);
        assert_eq!(counts, vec![0; 6]);
        assert_eq!(total, 0);
    }

    #[tokio::test]
    async fn stats_query_shapes_match_the_contract() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, body) = get(&app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        assert_eq!(
            value["query_shapes"],
            serde_json::json!({
                "total": 0,
                "buckets": [
                    {"label": "1", "count": 0},
                    {"label": "2", "count": 0},
                    {"label": "3-4", "count": 0},
                    {"label": "5-8", "count": 0},
                    {"label": "9-16", "count": 0},
                    {"label": "17+", "count": 0}
                ]
            })
        );

        // The field is additive: every field the endpoint served before is
        // still there.
        for field in [
            "documents",
            "index_version",
            "snapshot_date",
            "terms",
            "segments",
            "latency",
            "safety",
        ] {
            assert!(!value[field].is_null(), "stats lost {field}: {body}");
        }
        assert!(value["latency"]["buckets"].is_array(), "{body}");
    }

    /// `events` from `/api/v1/stats`: successful trial views and match
    /// requests.
    async fn demand_events(app: &Router) -> (u64, u64) {
        let (status, body) = get(app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        let events = &value["events"];
        (
            events["trial_views"].as_u64().expect("trial_views"),
            events["match_requests"].as_u64().expect("match_requests"),
        )
    }

    #[tokio::test]
    async fn trial_views_count_only_served_records() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        for nct_id in ["NCT00000001", "NCT00000002"] {
            let (status, body) = get(&app, &format!("/api/v1/trial/{nct_id}")).await;
            assert_eq!(status, StatusCode::OK, "{nct_id}: {body}");
        }
        // A missing trial and a malformed id never reach a record.
        let (status, _) = get(&app, "/api/v1/trial/NCT99999999").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = get(&app, "/api/v1/trial/%FF").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        assert_eq!(demand_events(&app).await, (2, 0));
    }

    #[tokio::test]
    async fn match_requests_count_only_answered_requests() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let body = serde_json::json!({
            "age_years": 30,
            "sex": "female",
            "conditions": ["breast cancer"],
        })
        .to_string();

        let (status, response) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::OK, "{response}");

        // Invalid JSON, an invalid enum value, a structured-only profile and
        // an oversized body all answer 400 before matching, so none of them
        // is demand.
        for rejected in [
            "{not json".to_owned(),
            r#"{"sex": "unknown-value"}"#.to_owned(),
            serde_json::json!({ "age_years": 30 }).to_string(),
            serde_json::json!({ "notes": "a".repeat(matching::MAX_MATCH_BODY_BYTES) }).to_string(),
        ] {
            let (status, _) = post_json(&app, "/api/v1/match", &rejected).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }

        assert_eq!(demand_events(&app).await, (0, 1));
    }

    #[tokio::test]
    async fn stats_reports_events_as_aggregate_totals() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        // Exact shape on a fresh process: two totals, nothing else.
        let (status, body) = get(&app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        assert_eq!(
            value["events"],
            serde_json::json!({"trial_views": 0, "match_requests": 0})
        );
        // Additive: every field the endpoint served before is still there.
        for field in [
            "documents",
            "index_version",
            "snapshot_date",
            "terms",
            "segments",
            "latency",
            "query_shapes",
            "safety",
        ] {
            assert!(!value[field].is_null(), "stats lost {field}: {body}");
        }

        let (status, _) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
        let profile =
            serde_json::json!({ "age_years": 30, "conditions": ["breast cancer"] }).to_string();
        let (status, _) = post_json(&app, "/api/v1/match", &profile).await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = get(&app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("stats JSON");
        assert_eq!(
            value["events"],
            serde_json::json!({"trial_views": 1, "match_requests": 1})
        );
    }

    #[tokio::test]
    async fn demand_events_survive_an_index_reload() {
        let (_dir, shared, pointer) = swap_fixture();
        let app = router(Arc::clone(&shared));

        let (status, _) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
        let profile =
            serde_json::json!({ "age_years": 30, "conditions": ["breast cancer"] }).to_string();
        let (status, _) = post_json(&app, "/api/v1/match", &profile).await;
        assert_eq!(status, StatusCode::OK);

        std::fs::write(&pointer, "vB\n").expect("pointer");
        let (status, body) =
            post_with_header(&app, "/admin/reload", "x-admin-token", TEST_ADMIN_TOKEN).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(shared.index_version(), "B");

        // The process-wide registry is carried across the swap, so the demand
        // totals are not reset by a new index generation.
        assert_eq!(demand_events(&app).await, (1, 1));
    }

    #[tokio::test]
    async fn match_explanations_carry_the_criterion_text_and_kind() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let body = serde_json::json!({
            "age_years": 30,
            "sex": "female",
            "conditions": ["breast cancer", "diabetes"],
        })
        .to_string();

        let (status, body) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("match JSON");
        let explanation = value["likely_eligible"][0]["explanation"]
            .as_array()
            .expect("explanation array");
        assert_eq!(explanation.len(), 3);
        assert_eq!(explanation[0]["text"], "Age 18 years or older");
        assert_eq!(explanation[0]["kind"], "age");
        assert!(
            explanation[0]["line"]
                .as_str()
                .expect("line")
                .contains("[Age]"),
            "{explanation:?}"
        );
    }

    #[tokio::test]
    async fn match_returns_grouped_explained_results() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let body = serde_json::json!({
            "age_years": 30,
            "sex": "female",
            "conditions": ["breast cancer", "diabetes"],
        })
        .to_string();

        let (status, body) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("may be eligible based on the information provided"),
            "{body}"
        );
        assert!(body.contains("\"safety\""), "{body}");
        assert!(body.contains("\"explanation\""), "{body}");

        let value: serde_json::Value = serde_json::from_str(&body).expect("match JSON");
        let group = |name: &str| -> Vec<String> {
            value[name]
                .as_array()
                .expect("group array")
                .iter()
                .map(|entry| entry["nct_id"].as_str().expect("nct id").to_owned())
                .collect()
        };
        assert_eq!(group("likely_eligible"), vec!["NCT00000001"]);
        assert_eq!(group("possibly_eligible"), vec!["NCT00000003"]);
        assert_eq!(group("likely_ineligible"), vec!["NCT00000002"]);

        let first = &value["likely_eligible"][0];
        assert_eq!(first["verdict"], "likely_eligible");
        assert!(
            first["explanation"]
                .as_array()
                .is_some_and(|lines| !lines.is_empty())
        );
        assert_eq!(first["safety"], crate::SAFETY_STATEMENT);
    }

    #[tokio::test]
    async fn match_rejects_bad_json() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, _) = post_json(&app, "/api/v1/match", "{not json").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = post_json(&app, "/api/v1/match", r#"{"sex": "unknown-value"}"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn match_rejects_a_male_profile_marked_pregnant() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let body = serde_json::json!({ "sex": "male", "pregnant": true }).to_string();

        let (status, response) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let value: serde_json::Value = serde_json::from_str(&response).expect("error JSON");
        assert_eq!(
            value["error"],
            "a profile cannot be both male and pregnant; change sex or clear pregnancy"
        );
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);
    }

    #[tokio::test]
    async fn match_accepts_consistent_sex_and_pregnancy_combinations() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        for body in [
            serde_json::json!({ "sex": "male", "pregnant": false, "conditions": ["breast cancer"] }),
            serde_json::json!({ "sex": "female", "pregnant": true, "conditions": ["breast cancer"] }),
            serde_json::json!({ "pregnant": true, "conditions": ["breast cancer"] }),
        ] {
            let (status, response) = post_json(&app, "/api/v1/match", &body.to_string()).await;
            assert_eq!(status, StatusCode::OK, "{body} -> {response}");
        }
    }

    #[tokio::test]
    async fn match_rejects_oversized_bodies() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let body =
            serde_json::json!({ "notes": "a".repeat(matching::MAX_MATCH_BODY_BYTES) }).to_string();
        assert!(body.len() > matching::MAX_MATCH_BODY_BYTES);

        let (status, _) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn match_is_deterministic_and_orders_by_search_score() {
        let (_dir, state) = test_state();
        let app = router(server(Arc::clone(&state)));
        let body = serde_json::json!({
            "age_years": 30,
            "sex": "female",
            "conditions": ["breast cancer", "diabetes"],
            "labs": [{"name": "creatinine", "value": 1.0, "unit": "mg/dL"}],
        })
        .to_string();

        let (first_status, first) = post_json(&app, "/api/v1/match", &body).await;
        let (second_status, second) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(first_status, StatusCode::OK);
        assert_eq!(second_status, StatusCode::OK);
        let first: serde_json::Value = serde_json::from_str(&first).expect("match JSON");
        let second: serde_json::Value = serde_json::from_str(&second).expect("match JSON");
        for group in ["likely_eligible", "possibly_eligible", "likely_ineligible"] {
            assert_eq!(first[group], second[group], "{group}");
        }

        // Within a group the order is search score descending, then NCT id.
        let hits = crate::search::search(&state, "breast cancer diabetes", 100).expect("search");
        let expected: Vec<&str> = hits
            .iter()
            .map(|hit| hit.nct_id.as_str())
            .filter(|id| ["NCT00000001", "NCT00000003"].contains(id))
            .collect();
        let actual: Vec<&str> = first["likely_eligible"]
            .as_array()
            .expect("group")
            .iter()
            .map(|entry| entry["nct_id"].as_str().expect("nct id"))
            .collect();
        assert_eq!(actual, expected);
    }

    #[tokio::test]
    async fn match_never_leaks_the_profile_body() {
        const MARKER: &str = "PRIVACY_MARKER_7f3a";
        let (dir, state) = test_state();
        let app = router(server(Arc::clone(&state)));
        let request_value = serde_json::json!({
            "age_years": 41,
            "conditions": [format!("condition {MARKER}")],
            "medications": [format!("medication {MARKER}")],
            "labs": [{"name": format!("lab {MARKER}"), "value": 1.0, "unit": "mg/dL"}],
            "notes": format!("notes {MARKER}"),
        });
        let body = request_value.to_string();

        let before = files_under(dir.path());
        let (status, response) = post_json(&app, "/api/v1/match", &body).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!response.contains(MARKER), "{response}");

        // Any logging path that debug-prints the request sees redacted fields.
        let request: MatchRequest = serde_json::from_value(request_value).expect("request");
        assert!(!format!("{request:?}").contains(MARKER));

        // The only log line of a match request carries counts and timing.
        let outcome = matching::run_match(&state, &request).expect("match");
        assert!(!matching::audit_line(&outcome).contains(MARKER));

        // Nothing was written, and no file carries the marker.
        let after = files_under(dir.path());
        assert_eq!(before, after);
        for path in after.keys() {
            let bytes = std::fs::read(path).expect("file");
            assert!(
                !String::from_utf8_lossy(&bytes).contains(MARKER),
                "{}",
                path.display()
            );
        }

        // Match results are not cached, so no profile-derived data is either.
        assert_eq!(state.cache_len(), 0);
    }

    #[tokio::test]
    async fn extract_returns_fields_with_spans() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let notes = "45 year old female, creatinine 1.2 mg/dL, ECOG 1";
        let body = serde_json::json!({ "notes": notes }).to_string();

        let (status, body) = post_json(&app, "/api/v1/profile/extract", &body).await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).expect("extract JSON");
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);
        let fields = value["extracted"].as_array().expect("extracted array");
        let pairs: Vec<(&str, &str)> = fields
            .iter()
            .map(|field| {
                (
                    field["field"].as_str().expect("field"),
                    field["value"].as_str().expect("value"),
                )
            })
            .collect();
        assert!(pairs.contains(&("age", "45")), "{pairs:?}");
        assert!(pairs.contains(&("sex", "female")), "{pairs:?}");
        assert!(
            pairs.contains(&("lab", "creatinine 1.2 mg/dL")),
            "{pairs:?}"
        );
        assert!(pairs.contains(&("performance_status", "1")), "{pairs:?}");

        for field in fields {
            let span = field["span"].as_array().expect("span");
            let start = usize::try_from(span[0].as_u64().expect("start")).expect("start");
            let end = usize::try_from(span[1].as_u64().expect("end")).expect("end");
            assert!(start < end && end <= notes.len(), "{field}");
            let source = &notes[start..end];
            assert!(
                source.contains(field["value"].as_str().expect("value")),
                "{field} vs {source:?}"
            );
        }
    }

    #[tokio::test]
    async fn extract_rejects_bad_and_oversized_bodies() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        let (status, _) = post_json(&app, "/api/v1/profile/extract", "{not json").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let body =
            serde_json::json!({ "notes": "a".repeat(matching::MAX_MATCH_BODY_BYTES) }).to_string();
        let (status, _) = post_json(&app, "/api/v1/profile/extract", &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn extract_never_leaks_the_notes() {
        const MARKER: &str = "PRIVACY_MARKER_7f3a";
        let (dir, state) = test_state();
        let app = router(server(Arc::clone(&state)));
        let body = serde_json::json!({ "notes": format!("45 year old {MARKER}") }).to_string();

        let before = files_under(dir.path());
        let (status, response) = post_json(&app, "/api/v1/profile/extract", &body).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!response.contains(MARKER), "{response}");

        let request: crate::profile::ExtractRequest = serde_json::from_str(&body).expect("request");
        assert!(!format!("{request:?}").contains(MARKER));

        let after = files_under(dir.path());
        assert_eq!(before, after);
        assert_eq!(state.cache_len(), 0);
    }

    #[tokio::test]
    async fn metrics_endpoint_serves_the_exposition_format() {
        let (_dir, state) = test_state();
        let app = router(server_with_token(Arc::clone(&state)));

        let (status, headers, body) = scrape(&app).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers.get("content-type").expect("content-type"),
            "text/plain; version=0.0.4"
        );
        assert!(
            body.contains("# TYPE http_requests_total counter"),
            "{body}"
        );
        assert!(body.contains("index_version{version=\"test\"} 1"), "{body}");

        // Every non-comment line is `name[{labels}] value`.
        let mut samples = 0;
        for line in body.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            samples += 1;
            let (head, value) = line.rsplit_once(' ').expect("sample has a value");
            assert!(value.parse::<f64>().is_ok(), "{line}");
            assert!(
                head.chars().next().is_some_and(|c| c.is_ascii_alphabetic()),
                "{line}"
            );
            assert!(!head.contains(' '), "{line}");
        }
        assert!(samples > 0, "{body}");
    }

    #[tokio::test]
    async fn metrics_is_hidden_when_no_admin_token_is_configured() {
        let (_dir, state) = test_state();
        let app = router(server(Arc::clone(&state)));

        // 404, not 401: with no token there is nothing to authenticate against,
        // so the deployment does not advertise that the endpoint exists.
        let (status, _, body) = get_response(&app, "/metrics", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.is_empty(), "{body}");

        // Liveness stays open: it is the CloudFront-facing probe.
        assert_eq!(get_response(&app, "/healthz", None).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn metrics_requires_the_admin_token_when_one_is_configured() {
        let (_dir, state) = test_state();
        let app = router(server_with_token(Arc::clone(&state)));

        for header in [
            None,
            Some(("authorization", "Bearer wrong")),
            Some(("authorization", "token-no-scheme")),
            Some(("x-admin-token", "wrong")),
        ] {
            let (status, _, body) = get_response(&app, "/metrics", header).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{header:?}");
            let value: serde_json::Value = serde_json::from_str(&body).expect("401 JSON");
            assert_eq!(value["error"].as_str(), Some("admin token required"));
            assert_eq!(value["safety"].as_str(), Some(crate::SAFETY_STATEMENT));
        }

        // The same two presentations /admin/reload accepts work here.
        assert_eq!(scrape(&app).await.0, StatusCode::OK);
        assert_eq!(
            get_response(&app, "/metrics", Some(("x-admin-token", TEST_ADMIN_TOKEN)))
                .await
                .0,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn rate_limiter_allows_the_burst_then_returns_429() {
        let (_dir, state) = test_state();
        let app = router_with_config(
            server_with_token(state),
            ServerConfig {
                limiter: Arc::new(RateLimiter::new(0.001, 1)),
                ..ServerConfig::default()
            },
        );

        let (status, _, _) = get_response(&app, "/api/v1/stats", None).await;
        assert_eq!(status, StatusCode::OK);

        let (status, headers, body) = get_response(&app, "/api/v1/stats", None).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(headers.get("retry-after").expect("retry-after"), "1000");
        let value: serde_json::Value = serde_json::from_str(&body).expect("429 JSON");
        assert!(
            value["error"]
                .as_str()
                .expect("error")
                .contains("rate limit"),
            "{body}"
        );
        assert_eq!(value["safety"], crate::SAFETY_STATEMENT);

        // Probes stay available under load, and the scrape is exempt from the
        // limiter: a token-authenticated scrape must never answer 429.
        assert_eq!(get_response(&app, "/healthz", None).await.0, StatusCode::OK);
        assert_eq!(scrape(&app).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn rate_limiter_trusted_proxy_keys_by_viewer_address() {
        let viewer_a = ("cloudfront-viewer-address", "1.2.3.4:5678");
        let viewer_b = ("cloudfront-viewer-address", "5.6.7.8:1234");

        // Trusted-proxy on: each viewer gets its own bucket even though the
        // in-process peer is the same (unspecified) address for every request.
        let (_dir, state) = test_state();
        let app = router_with_config(
            server(state),
            ServerConfig {
                limiter: Arc::new(RateLimiter::new(0.001, 1).with_trusted_proxy(true)),
                ..ServerConfig::default()
            },
        );
        assert_eq!(
            get_response(&app, "/api/v1/stats", Some(viewer_a)).await.0,
            StatusCode::OK
        );
        assert_eq!(
            get_response(&app, "/api/v1/stats", Some(viewer_a)).await.0,
            StatusCode::TOO_MANY_REQUESTS
        );
        // A different viewer behind the same peer is not collapsed.
        assert_eq!(
            get_response(&app, "/api/v1/stats", Some(viewer_b)).await.0,
            StatusCode::OK
        );
        // No header: peer fallback (here the same unspecified peer) is limited
        // on its second request, and X-Forwarded-For does not buy a bucket.
        assert_eq!(
            get_response(&app, "/api/v1/stats", None).await.0,
            StatusCode::OK
        );
        assert_eq!(
            get_response(&app, "/api/v1/stats", Some(("x-forwarded-for", "9.9.9.9")))
                .await
                .0,
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn rate_limiter_default_mode_ignores_viewer_and_forwarded_headers() {
        let (_dir, state) = test_state();
        let app = router_with_config(
            server(state),
            ServerConfig {
                limiter: Arc::new(RateLimiter::new(0.001, 1)),
                ..ServerConfig::default()
            },
        );
        // Default mode: the viewer header and X-Forwarded-For are ignored, so
        // all requests share the peer bucket and the second one is limited.
        assert_eq!(
            get_response(
                &app,
                "/api/v1/stats",
                Some(("cloudfront-viewer-address", "1.2.3.4:5678"))
            )
            .await
            .0,
            StatusCode::OK
        );
        assert_eq!(
            get_response(
                &app,
                "/api/v1/stats",
                Some(("cloudfront-viewer-address", "5.6.7.8:1234"))
            )
            .await
            .0,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            get_response(&app, "/api/v1/stats", Some(("x-forwarded-for", "9.9.9.9")))
                .await
                .0,
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn logs_never_contain_query_or_profile_text() {
        const MARKER: &str = "LOG_PRIVACY_MARKER_9c1e";
        let (_dir, state) = test_state();
        let buffer = LogBuffer::default();
        let app = router_with_config(
            server(Arc::clone(&state)),
            ServerConfig {
                logger: buffer.logger(),
                ..ServerConfig::default()
            },
        );

        let (status, _) = get(&app, &format!("/api/v1/search?q=breast%20{MARKER}")).await;
        assert_eq!(status, StatusCode::OK);

        let profile = serde_json::json!({
            "age_years": 41,
            "conditions": [format!("condition {MARKER}")],
            "notes": format!("notes {MARKER}"),
        })
        .to_string();
        let (status, _) = post_json(&app, "/api/v1/match", &profile).await;
        assert_eq!(status, StatusCode::OK);

        let logs = buffer.contents();
        assert!(!logs.contains(MARKER), "marker leaked into logs:\n{logs}");
        let lines: Vec<serde_json::Value> = logs
            .lines()
            .map(|line| serde_json::from_str(line).expect("JSON log line"))
            .collect();
        assert!(
            lines
                .iter()
                .any(|line| line["route"] == "/api/v1/search" && line["status"] == 200),
            "{logs}"
        );
        assert!(lines.iter().any(|line| line["msg"] == "match"), "{logs}");
        for line in &lines {
            assert!(line["ts"].is_string(), "{line}");
            assert!(line["level"].is_string(), "{line}");
            assert!(line["request_id"].is_string(), "{line}");
        }
    }

    #[tokio::test]
    async fn request_id_header_is_used_when_present() {
        let (_dir, state) = test_state();
        let buffer = LogBuffer::default();
        let app = router_with_config(
            server(state),
            ServerConfig {
                logger: buffer.logger(),
                ..ServerConfig::default()
            },
        );

        let (status, _, _) =
            get_response(&app, "/healthz", Some(("x-request-id", "req-abc-123"))).await;
        assert_eq!(status, StatusCode::OK);

        let logs = buffer.contents();
        let line: serde_json::Value =
            serde_json::from_str(logs.lines().next().expect("one line")).expect("JSON");
        assert_eq!(line["request_id"], "req-abc-123");
    }

    #[tokio::test]
    async fn search_metrics_count_queries_and_cache_outcomes() {
        let (_dir, state) = test_state();
        let app = router(server_with_token(Arc::clone(&state)));

        for _ in 0..2 {
            let (status, _) = get(&app, "/api/v1/search?q=breast%20cancer").await;
            assert_eq!(status, StatusCode::OK);
        }

        let (status, _, body) = scrape(&app).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("search_queries_total 2"), "{body}");
        assert!(body.contains("cache_misses_total 1"), "{body}");
        assert!(body.contains("cache_hits_total 1"), "{body}");
        assert!(
            body.contains("http_requests_total{route=\"/api/v1/search\",status=\"200\"} 2"),
            "{body}"
        );
        assert!(
            body.contains("http_request_duration_seconds_count{route=\"/api/v1/search\"} 2"),
            "{body}"
        );
    }

    #[tokio::test]
    async fn admin_reload_swaps_and_rolls_back_with_a_token() {
        let (_dir, shared, pointer) = swap_fixture();
        let app = router(Arc::clone(&shared));

        // Wrong token: rejected, nothing swapped.
        let (status, _) = post_with_header(&app, "/admin/reload", "x-admin-token", "wrong").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(shared.index_version(), "A");

        std::fs::write(&pointer, "vB\n").expect("pointer");
        let (status, body) = post_with_header(
            &app,
            "/admin/reload",
            "authorization",
            &format!("Bearer {TEST_ADMIN_TOKEN}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("reload JSON");
        assert_eq!(value["previous_version"], "A");
        assert_eq!(value["index_version"], "B");
        assert_eq!(shared.index_version(), "B");

        // Rollback: repoint at A and reload again.
        std::fs::write(&pointer, "vA\n").expect("pointer");
        let (status, body) =
            post_with_header(&app, "/admin/reload", "x-admin-token", TEST_ADMIN_TOKEN).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(shared.index_version(), "A");
    }

    #[tokio::test]
    async fn admin_reload_reports_a_failed_load_and_keeps_serving() {
        let (_dir, shared, pointer) = swap_fixture();
        let app = router(Arc::clone(&shared));
        // The pointer names a version directory that does not exist.
        std::fs::write(&pointer, "missing\n").expect("pointer");
        let (status, body) =
            post_with_header(&app, "/admin/reload", "x-admin-token", TEST_ADMIN_TOKEN).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(body.contains("still serving A"), "{body}");
        assert_eq!(shared.index_version(), "A");
        assert_eq!(
            shared.generation(),
            0,
            "a failed reload must not count as a swap"
        );
    }

    #[tokio::test]
    async fn admin_reload_is_disabled_without_a_configured_token() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        let (status, body) =
            post_with_header(&app, "/admin/reload", "x-admin-token", "anything").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("BROWS_PRIV_ADMIN_TOKEN"), "{body}");
    }

    #[tokio::test]
    async fn oversized_bodies_are_rejected_on_every_post_route() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        // Match: one byte over the documented cap is a 400...
        let body = vec![b' '; matching::MAX_MATCH_BODY_BYTES + 1];
        let (status, _) = post_raw(
            &app,
            "/api/v1/match",
            body,
            Some(("content-type", "application/json")),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // ...and a body over axum's default limit is a 413 before the handler.
        let body = vec![b' '; 3 * 1024 * 1024];
        let (status, _) = post_raw(
            &app,
            "/api/v1/match",
            body,
            Some(("content-type", "application/json")),
        )
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

        // Reload reads headers only: an oversized body is ignored and the
        // endpoint answers its usual "not configured" status.
        let body = vec![b'x'; 3 * 1024 * 1024];
        let (status, _) = post_raw(
            &app,
            "/admin/reload",
            body,
            Some(("x-admin-token", "anything")),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn trial_detail_rejects_path_traversal() {
        let (_dir, state) = test_state();
        let app = router(server(state));
        for uri in [
            "/api/v1/trial/..%2f..",
            "/api/v1/trial/%2e%2e%2f%2e%2e",
            "/api/v1/trial/..%2f..%2fCargo.toml",
            "/api/v1/trial/%2e%2e",
            "/api/v1/trial/....//....//etc/passwd",
        ] {
            let (status, body) = get(&app, uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {body}");
        }
        // Normal detail access still works after the attempts.
        let (status, _) = get(&app, "/api/v1/trial/NCT00000001").await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn malformed_utf8_is_rejected_without_panicking() {
        let (_dir, state) = test_state();
        let app = router(server(state));

        // Invalid UTF-8 in the match body.
        let (status, _) = post_raw(&app, "/api/v1/match", vec![0xFF, 0xFE, 0xFD], None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Invalid UTF-8 percent-encoded in the query string: axum decodes the
        // query lossily to replacement characters, which tokenize to no
        // terms. A query with no positive free-text term is rejected with
        // 400 (filter-only/negation-only rule) and must never panic.
        let (status, body) = get(&app, "/api/v1/search?q=%FF%FE").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let value: serde_json::Value = serde_json::from_str(&body).expect("JSON error body");
        assert_eq!(
            value["error"],
            super::search::MISSING_TEXT_MESSAGE,
            "{body}"
        );

        // Invalid UTF-8 in a path segment.
        let (status, _) = get(&app, "/api/v1/trial/%FF").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
