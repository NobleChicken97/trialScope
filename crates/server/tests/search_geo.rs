//! `GET /api/v1/search` proximity search: `lat`/`lon`/`radius_km`,
//! `sort=distance`, the `distance_km` result field, and the location
//! filters `city:`/`state:`.
//!
//! The fixture mirrors `search_requires_text.rs` (an in-memory router over a
//! temporary index/store) with docs carrying `locations`: Ghent, Brussels,
//! Berlin, no locations, and a Ghent doc whose `lat` is null.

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

const GHENT: &str = "lat=51.05&lon=3.71667";

fn fixture_docs() -> Vec<Value> {
    vec![
        json!({
            "nct_id": "NCT00000001",
            "brief_title": "Breast cancer trial",
            "summary": "A study of breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "locations": [{"facility": "AZ Maria Middelares", "city": "Ghent",
                "state": "Oost-Vlaanderen", "zip": "9000", "country": "Belgium",
                "lat": 51.05, "lon": 3.71667}],
        }),
        json!({
            "nct_id": "NCT00000002",
            "brief_title": "Breast cancer trial",
            "summary": "A study of breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "locations": [{"facility": "", "city": "Brussels",
                "state": "Brussels-Capital", "zip": "1000", "country": "Belgium",
                "lat": 50.85, "lon": 4.35}],
        }),
        json!({
            "nct_id": "NCT00000003",
            "brief_title": "Breast cancer trial",
            "summary": "A study of breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "locations": [{"facility": "", "city": "Berlin", "state": "",
                "zip": "10115", "country": "Germany", "lat": 52.52, "lon": 13.405}],
        }),
        json!({
            "nct_id": "NCT00000004",
            "brief_title": "Breast cancer trial",
            "summary": "A study of breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
        }),
        json!({
            "nct_id": "NCT00000005",
            "brief_title": "Breast cancer trial",
            "summary": "A study of breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "locations": [{"facility": "", "city": "Ghent",
                "state": "Oost-Vlaanderen", "zip": "", "country": "",
                "lat": null, "lon": 3.71667}],
        }),
    ]
}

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
            "format=browspriv-index-manifest\nindex_version=geo\n\
             doc_count={}\nsegment_count={}\nterm_count={}\n",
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

fn build_router(state: Arc<AppState>) -> Router {
    let config = ServerConfig {
        limiter: Arc::new(RateLimiter::new(1_000_000.0, 1_000_000)),
        logger: Logger::default(),
    };
    router_with_config(Arc::new(ServerState::new(state, None, None)), config)
}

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

fn results(body: &str) -> Vec<Value> {
    let value: Value = serde_json::from_str(body).expect("JSON body");
    value["results"].as_array().expect("results array").clone()
}

fn ids(body: &str) -> Vec<String> {
    results(body)
        .iter()
        .map(|r| r["nct_id"].as_str().expect("nct_id").to_owned())
        .collect()
}

#[tokio::test]
async fn radius_restricts_results_and_adds_distance() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    let (status, body) = get(
        &app,
        &format!("/api/v1/search?q=cancer&{GHENT}&radius_km=25"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), ["NCT00000001"], "{body}");
    assert_eq!(results(&body)[0]["distance_km"], 0.0, "{body}");

    let (status, body) = get(
        &app,
        &format!("/api/v1/search?q=cancer&{GHENT}&radius_km=100"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), ["NCT00000001", "NCT00000002"], "{body}");
    let brussels = results(&body)[1]["distance_km"]
        .as_f64()
        .expect("brussels distance");
    assert!((40.0..=55.0).contains(&brussels), "{brussels}");
    assert!(
        ((brussels * 10.0).round() - brussels * 10.0).abs() < 1e-9,
        "one decimal: {brussels}"
    );
}

#[tokio::test]
async fn distance_absent_without_point_and_sorted_by_distance() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    let (status, body) = get(&app, "/api/v1/search?q=cancer").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(results(&body).len(), 5, "{body}");
    assert!(
        results(&body)
            .iter()
            .all(|r| r.get("distance_km").is_none()),
        "no lat/lon: {body}"
    );

    let (status, body) = get(
        &app,
        &format!("/api/v1/search?q=cancer&{GHENT}&sort=distance"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ordered = ids(&body);
    assert_eq!(
        &ordered[..3],
        ["NCT00000001", "NCT00000002", "NCT00000003"],
        "{body}"
    );
    let mut rest = ordered[3..].to_vec();
    rest.sort();
    assert_eq!(rest, ["NCT00000004", "NCT00000005"], "{body}");
    for result in &results(&body)[3..] {
        assert!(result.get("distance_km").is_none(), "{body}");
    }
}

#[tokio::test]
async fn invalid_proximity_parameters_answer_400() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    for (suffix, expected) in [
        ("lat=51.05", "lat and lon must be given together"),
        ("lon=3.71667", "lat and lon must be given together"),
        ("lat=91&lon=3.71667", "lat must be between -90 and 90"),
        ("lat=51.05&lon=-181", "lon must be between -180 and 180"),
        ("radius_km=25", "radius_km requires lat and lon"),
        (
            "lat=51.05&lon=3.71667&radius_km=0",
            "radius_km must be greater than 0 and at most 20000",
        ),
        (
            "lat=51.05&lon=3.71667&radius_km=20001",
            "radius_km must be greater than 0 and at most 20000",
        ),
        ("sort=distance", "sort=distance requires lat and lon"),
    ] {
        let uri = format!("/api/v1/search?q=cancer&{suffix}");
        let (status, body) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
        let value: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("{uri}: {body}"));
        assert_eq!(value["error"], expected, "{uri}: {body}");
        assert_eq!(value["safety"], SAFETY_STATEMENT, "{uri}: {body}");
    }

    // Non-numeric values take the Query rejection path (400, like k=abc).
    let (status, body) = get(&app, "/api/v1/search?q=cancer&lat=abc&lon=3.71667").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn city_and_state_filters_and_textless_rejection() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    for (query, expected) in [
        ("cancer city:ghent", vec!["NCT00000001", "NCT00000005"]),
        ("cancer CITY:Brussels", vec!["NCT00000002"]),
        (
            "cancer state:oost-vlaanderen",
            vec!["NCT00000001", "NCT00000005"],
        ),
        ("cancer city:Paris", vec![]),
    ] {
        let uri = format!("/api/v1/search?q={}", percent_encode(query));
        let (status, body) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        assert_eq!(ids(&body), expected, "{uri}: {body}");
    }

    for query in ["city:Ghent", "state:Oost-Vlaanderen"] {
        let uri = format!("/api/v1/search?q={}", percent_encode(query));
        let (status, body) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    }
}

#[tokio::test]
async fn radii_do_not_cross_contaminate_the_cache() {
    let (_dir, state) = build_server_state();
    let app = build_router(state);

    // Prime the cache with the narrow radius, then ask the wider one: if
    // the geo filter were missing from the cache key the second answer
    // would wrongly replay the first.
    let (status, body) = get(
        &app,
        &format!("/api/v1/search?q=cancer&{GHENT}&radius_km=25"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), ["NCT00000001"], "{body}");

    let (status, body) = get(
        &app,
        &format!("/api/v1/search?q=cancer&{GHENT}&radius_km=100"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), ["NCT00000001", "NCT00000002"], "{body}");

    // And the narrow answer is still narrow on a later hit.
    let (status, body) = get(
        &app,
        &format!("/api/v1/search?q=cancer&{GHENT}&radius_km=25"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), ["NCT00000001"], "{body}");
}
