//! `GET /api/v1/search` rejects a query with no positive free-text term or
//! phrase.
//!
//! `status:`, `phase:`, `country:`, `city:` and `state:` clauses only narrow retrieved
//! candidates, and negated clauses only exclude documents, so a query made
//! solely of those has no retrieval plan. Before this contract it silently
//! answered `200 {"results": []}`; now it answers `400` with the standard
//! `ErrorResponse` (including for `format=csv` / `format=trec`), while text,
//! phrase, text+filter and text-field (`condition:`) queries are unchanged.
//!
//! The fixture index is built in a temporary directory because the
//! `#[cfg(test)]` fixtures module is not visible to integration tests. Nothing
//! under `data/` is read and no fixture is modified.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use browspriv_indexer::attributes::AttributesBuilder;
use browspriv_indexer::builder::{IndexBuilder, IndexConfig};
use browspriv_server::SAFETY_STATEMENT;
use browspriv_server::logging::Logger;
use browspriv_server::ranking::RankingConfig;
use browspriv_server::rate_limit::RateLimiter;
use browspriv_server::routes::{ServerConfig, router_with_config};
use browspriv_server::state::{AppState, INDEX_MANIFEST_FILE};
use browspriv_server::swap::ServerState;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt as _;

/// Message the server returns when a query has no positive free-text text.
const MISSING_TEXT_MESSAGE: &str = "q must include a free-text term or phrase; status:, phase:, country:, city: and state: filters and -negations only narrow results";

/// Three small trials covering two conditions, three statuses and one
/// intervention.
fn fixture_docs() -> Vec<Value> {
    vec![
        json!({
            "nct_id": "NCT00000001",
            "brief_title": "Breast cancer chemotherapy trial",
            "summary": "A study of chemotherapy in breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "phase": "PHASE2",
            "countries": ["United States"],
            "interventions": [{"type": "DRUG", "name": "Tamoxifen"}],
            "snapshot_date": "2026-12-06",
        }),
        json!({
            "nct_id": "NCT00000002",
            "brief_title": "Diabetes metformin response",
            "summary": "Metformin in type 2 diabetes.",
            "conditions": ["Diabetes"],
            "status": "COMPLETED",
            "phase": "PHASE3",
            "countries": ["Canada"],
            "interventions": [{"type": "DRUG", "name": "Metformin"}],
            "snapshot_date": "2026-12-06",
        }),
        json!({
            "nct_id": "NCT00000003",
            "brief_title": "Breast cancer prevention",
            "summary": "Prevention study for breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "phase": "PHASE1",
            "countries": ["Belgium"],
            "snapshot_date": "2026-12-06",
        }),
    ]
}

/// Writes JSON values as one zstd-compressed JSON line each.
fn write_zstd_lines(path: &Path, values: &[Value]) {
    let mut encoder = zstd::stream::write::Encoder::new(File::create(path).expect("data file"), 3)
        .expect("zstd encoder");
    for value in values {
        writeln!(
            encoder,
            "{}",
            serde_json::to_string(value).expect("serialized line")
        )
        .expect("line written");
    }
    encoder.finish().expect("zstd finish");
}

/// Builds the on-disk index, attributes, store and empty rules for the
/// fixture trials, then loads the server state.
fn build_server_state() -> (TempDir, Arc<AppState>) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let index_dir = dir.path().join("index");
    let store_dir = dir.path().join("store");
    let rules_dir = dir.path().join("rules");
    fs::create_dir_all(&store_dir).expect("store directory");
    fs::create_dir_all(&rules_dir).expect("rules directory");

    let docs = fixture_docs();
    write_zstd_lines(&store_dir.join("docs.jsonl.zst"), &docs);
    write_zstd_lines(&rules_dir.join("rules.jsonl.zst"), &[]);

    let mut builder =
        IndexBuilder::create(&index_dir, IndexConfig::new(1_000_000)).expect("index builder");
    for (id, doc) in docs.iter().enumerate() {
        builder
            .add_document(u32::try_from(id).expect("document id"), doc)
            .expect("document added");
    }
    let summary = builder.finish().expect("index finished");

    let mut attributes = AttributesBuilder::new();
    for doc in &docs {
        attributes.push(doc);
    }
    attributes.finish(&index_dir).expect("attributes");

    fs::write(
        index_dir.join(INDEX_MANIFEST_FILE),
        format!(
            "format=browspriv-index-manifest\nindex_version=requires-text\ndoc_count={}\nsegment_count={}\nterm_count={}\n",
            docs.len(),
            summary.segments.len(),
            summary.stats.terms
        ),
    )
    .expect("manifest");

    let state =
        AppState::load_with_ranking(&index_dir, &store_dir, &rules_dir, RankingConfig::default())
            .expect("server state");
    (dir, Arc::new(state))
}

/// Builds the router with a limiter wide enough for the test requests.
fn build_router(state: Arc<AppState>) -> Router {
    let config = ServerConfig {
        limiter: Arc::new(RateLimiter::new(1_000_000.0, 1_000_000)),
        logger: Logger::default(),
    };
    router_with_config(Arc::new(ServerState::new(state, None, None)), config)
}

/// Percent-encodes a query value, keeping only RFC 3986 unreserved bytes.
fn percent_encode(input: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}").expect("write to string");
        }
    }
    encoded
}

/// Sends one request through the router and returns `(status, body)`.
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
        .expect("infallible service");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("response body")
        .to_bytes();
    (
        status,
        String::from_utf8(body.to_vec()).expect("utf-8 body"),
    )
}

/// Asserts that a query rejected with 400 carries the standard error body.
async fn assert_rejected(app: &Router, uri: &str, expected: &str) {
    let (status, body) = get(app, uri).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    let value: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("{uri}: {body}"));
    assert_eq!(value["error"], expected, "{uri}: {body}");
    assert_eq!(value["safety"], SAFETY_STATEMENT, "{uri}: {body}");
}

/// Number of results in a 200 JSON search response.
fn result_count(uri: &str, body: &str) -> usize {
    let value: Value = serde_json::from_str(body).unwrap_or_else(|_| panic!("{uri}: {body}"));
    value["results"]
        .as_array()
        .unwrap_or_else(|| panic!("{uri}: no results array: {body}"))
        .len()
}

#[tokio::test]
async fn filter_only_and_negation_only_queries_answer_400() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    for query in [
        "status:RECRUITING",
        "country:India",
        "city:Ghent",
        "state:Oost-Vlaanderen",
        "phase:PHASE3",
        "-placebo",
    ] {
        let uri = format!("/api/v1/search?q={}", percent_encode(query));
        assert_rejected(&app, &uri, MISSING_TEXT_MESSAGE).await;
    }
}

#[tokio::test]
async fn empty_query_still_answers_400() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    let (status, body) = get(&app, "/api/v1/search?q=").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let value: Value = serde_json::from_str(&body).expect("JSON body");
    assert_eq!(value["error"], "q must not be empty", "{body}");
}

#[tokio::test]
async fn filter_only_queries_answer_400_in_every_format() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    for format in ["json", "csv", "trec"] {
        for query in ["status:RECRUITING", "-placebo"] {
            let uri = format!("/api/v1/search?q={}&format={format}", percent_encode(query));
            assert_rejected(&app, &uri, MISSING_TEXT_MESSAGE).await;
        }
    }
    // A valid query keeps its CSV output.
    let (status, body) = get(&app, "/api/v1/search?q=breast&format=csv").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.lines().count() > 1, "{body}");
}

#[tokio::test]
async fn text_phrase_filter_and_text_field_queries_still_answer_200() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    for (query, expected) in [
        ("breast", 2),
        ("breast status:RECRUITING", 2),
        ("\"breast cancer\"", 2),
        ("condition:breast", 2),
        ("breast -placebo", 2),
        ("intervention:metformin", 1),
    ] {
        let uri = format!("/api/v1/search?q={}", percent_encode(query));
        let (status, body) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        assert_eq!(result_count(&uri, &body), expected, "{uri}: {body}");
    }

    // k=0 with a valid text query keeps returning an empty 200.
    let (status, body) = get(&app, "/api/v1/search?q=breast&k=0").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(result_count("k=0", &body), 0, "{body}");
}
