//! axum routes and handlers for the public API v1.
//!
//! Endpoints: `/healthz`, `/api/v1/search`, `/api/v1/trial/{nct_id}` and
//! `/api/v1/stats`. Every JSON response carries the safety statement. The
//! search query is capped at [`MAX_QUERY_CHARS`] characters, `k` at
//! [`MAX_K`], and every request runs under a global [`REQUEST_TIMEOUT`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::SAFETY_STATEMENT;
use crate::search::{self, SearchResult};
use crate::state::{AppState, CacheKey};

/// Number of results returned when `k` is not given.
pub const DEFAULT_K: usize = 10;

/// Maximum number of results one request may return.
pub const MAX_K: usize = 100;

/// Maximum query length in characters.
pub const MAX_QUERY_CHARS: usize = 512;

/// Global request timeout.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Query parameters of the search endpoint.
#[derive(Debug, Deserialize)]
pub struct SearchParams {
    /// Query text.
    pub q: Option<String>,
    /// Number of results, default [`DEFAULT_K`], capped at [`MAX_K`].
    pub k: Option<usize>,
}

/// Search response body.
#[derive(Debug, Serialize)]
pub struct SearchResponse {
    /// Ranked results.
    pub results: Vec<SearchResult>,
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
    /// Safety statement.
    pub safety: &'static str,
}

/// Error response body.
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    /// Human-readable error message.
    pub error: String,
    /// Safety statement.
    pub safety: &'static str,
}

/// Builds the application router with `state` attached.
pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/api/v1/search", get(search_handler))
        .route("/api/v1/trial/{nct_id}", get(trial_handler))
        .route("/api/v1/stats", get(stats_handler))
        .layer(axum::middleware::from_fn(timeout_middleware))
        .with_state(state)
}

/// Liveness probe.
async fn healthz() -> &'static str {
    "ok"
}

/// Search handler: validates the query, then serves cached or fresh results.
async fn search_handler(
    State(state): State<Arc<AppState>>,
    Query(params): Query<SearchParams>,
) -> Response {
    let Some(query) = params.q else {
        return bad_request("q is required");
    };
    if query.trim().is_empty() {
        return bad_request("q must not be empty");
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return bad_request(&format!("q must be at most {MAX_QUERY_CHARS} characters"));
    }

    let k = params.k.unwrap_or(DEFAULT_K).min(MAX_K);
    let key = CacheKey::new(&state.index_version, &query, k);
    let started = Instant::now();

    let results = if let Some(cached) = state.cache_get(&key) {
        cached
    } else {
        match search::search(&state, &query, k) {
            Ok(results) => {
                state.cache_put(key, results.clone());
                results
            }
            Err(error) => return server_error(&error.to_string()),
        }
    };

    let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Json(SearchResponse {
        results,
        took_ms,
        safety: SAFETY_STATEMENT,
    })
    .into_response()
}

/// Trial detail handler: the full normalized record plus the safety field.
async fn trial_handler(State(state): State<Arc<AppState>>, Path(nct_id): Path<String>) -> Response {
    let Some(raw) = state.record(&nct_id) else {
        return not_found(&format!("unknown trial: {nct_id}"));
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Object(mut record)) => {
            record.insert(
                "safety".to_owned(),
                Value::String(SAFETY_STATEMENT.to_owned()),
            );
            Json(Value::Object(record)).into_response()
        }
        Ok(other) => Json(other).into_response(),
        Err(error) => server_error(&format!("stored record is not valid JSON: {error}")),
    }
}

/// Stats handler: counts, index version, snapshot date and segment count.
async fn stats_handler(State(state): State<Arc<AppState>>) -> Json<StatsResponse> {
    Json(StatsResponse {
        documents: state.document_count(),
        index_version: state.index_version.clone(),
        snapshot_date: state.snapshot_date.clone(),
        terms: state.term_count,
        segments: state.segments.len(),
        safety: SAFETY_STATEMENT,
    })
}

/// Global timeout middleware: answers 504 when a request exceeds
/// [`REQUEST_TIMEOUT`].
async fn timeout_middleware(request: Request, next: Next) -> Response {
    match tokio::time::timeout(REQUEST_TIMEOUT, next.run(request)).await {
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
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::router;
    use crate::fixtures::test_state;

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

    #[tokio::test]
    async fn search_returns_results_and_safety() {
        let (_dir, state) = test_state();
        let app = router(state);
        let (status, body) = get(&app, "/api/v1/search?q=breast%20cancer").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("NCT00000001"), "{body}");
        assert!(body.contains("\"safety\""), "{body}");
        assert!(body.contains("\"explanation\""), "{body}");
    }

    #[tokio::test]
    async fn search_rejects_missing_empty_and_overlong_queries() {
        let (_dir, state) = test_state();
        let app = router(state);

        let (status, _) = get(&app, "/api/v1/search").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = get(&app, "/api/v1/search?q=").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let long = "a".repeat(super::MAX_QUERY_CHARS + 1);
        let (status, _) = get(&app, &format!("/api/v1/search?q={long}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn trial_detail_returns_the_record_or_404() {
        let (_dir, state) = test_state();
        let app = router(state);

        let (status, body) = get(&app, "/api/v1/trial/NCT00000002").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Diabetes metformin response"), "{body}");
        assert!(body.contains("\"safety\""), "{body}");

        let (status, _) = get(&app, "/api/v1/trial/NCT99999999").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn stats_and_health() {
        let (_dir, state) = test_state();
        let app = router(state);

        let (status, body) = get(&app, "/api/v1/stats").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"documents\":3"), "{body}");
        assert!(body.contains("\"segments\""), "{body}");

        let (status, body) = get(&app, "/healthz").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "ok");
    }
}
