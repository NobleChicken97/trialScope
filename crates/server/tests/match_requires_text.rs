//! HTTP contract for `POST /api/v1/match`: a request must name either
//! explicit `nct_ids` or at least one free-text field (`conditions`,
//! `medications`, `notes`). A structured-only profile answers `400` before
//! any ruleset is evaluated.
//!
//! The fixture index is built in a temporary directory because the
//! `#[cfg(test)]` fixtures module is not visible to integration tests.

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
use browspriv_server::matching::MISSING_SEARCH_TEXT_ERROR;
use browspriv_server::ranking::RankingConfig;
use browspriv_server::routes::router;
use browspriv_server::state::{AppState, INDEX_MANIFEST_FILE};
use browspriv_server::swap::ServerState;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt as _;

/// A tiny on-disk index, attribute columns, document store, rules file and
/// manifest in a temporary directory, plus the server state loaded from them.
struct Fixture {
    /// Owns the temporary tree; dropping it removes the index.
    dir: TempDir,
    /// Loaded server state over the fixture index.
    state: Arc<AppState>,
}

impl Fixture {
    /// Builds the fixture and loads the server state from it.
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temporary directory");
        let index_dir = dir.path().join("index");
        let store_dir = dir.path().join("store");
        let rules_dir = dir.path().join("rules");
        fs::create_dir_all(&store_dir).expect("store directory");
        fs::create_dir_all(&rules_dir).expect("rules directory");

        let docs = fixture_docs();
        write_zstd_lines(&store_dir.join("docs.jsonl.zst"), &docs);
        write_zstd_lines(&rules_dir.join("rules.jsonl.zst"), &fixture_rules());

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
                "format=browspriv-index-manifest\nindex_version=text\ndoc_count={}\nsegment_count={}\nterm_count={}\n",
                docs.len(),
                summary.segments.len(),
                summary.stats.terms
            ),
        )
        .expect("manifest");

        let state = AppState::load_with_ranking(
            &index_dir,
            &store_dir,
            &rules_dir,
            RankingConfig::default(),
        )
        .expect("server state");
        Self {
            dir,
            state: Arc::new(state),
        }
    }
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

/// Three small trials covering two conditions, two statuses and an
/// intervention.
fn fixture_docs() -> Vec<Value> {
    vec![
        json!({
            "nct_id": "NCT00000001",
            "brief_title": "Breast cancer chemotherapy trial",
            "summary": "A study of chemotherapy in breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "interventions": [{"type": "DRUG", "name": "Tamoxifen"}],
            "snapshot_date": "2026-12-06",
        }),
        json!({
            "nct_id": "NCT00000002",
            "brief_title": "Diabetes metformin response",
            "summary": "Metformin in type 2 diabetes.",
            "conditions": ["Diabetes"],
            "status": "COMPLETED",
            "interventions": [{"type": "DRUG", "name": "Metformin"}],
            "snapshot_date": "2026-12-06",
        }),
        json!({
            "nct_id": "NCT00000003",
            "brief_title": "Breast cancer prevention",
            "summary": "Prevention study for breast cancer.",
            "conditions": ["Breast Cancer"],
            "status": "RECRUITING",
            "snapshot_date": "2026-12-06",
        }),
    ]
}

/// One empty-slots object of a fixture criterion.
fn empty_slots() -> Value {
    json!({
        "conditions": [],
        "drugs": [],
        "lab": null,
        "time_window": null,
        "negated": false,
    })
}

/// One fixture criterion with full confidence and a span over its text.
fn criterion(id: u32, polarity: &str, kind: &str, text: &str, slots: &Value) -> Value {
    json!({
        "id": id,
        "polarity": polarity,
        "kind": kind,
        "slots": slots,
        "confidence": 1.0,
        "span": [0, text.len()],
        "text": text,
    })
}

/// Parsed rules for the three fixture trials: one trial per verdict bucket
/// for a breast-cancer profile with an age and a pregnancy criterion.
fn fixture_rules() -> Vec<Value> {
    vec![
        json!({
            "trial_nct": "NCT00000001",
            "criteria": [
                criterion(0, "inclusion", "age", "Age 18 years or older", &empty_slots()),
                criterion(1, "inclusion", "condition", "Diagnosis of breast cancer",
                    &json!({"conditions": ["breast cancer"], "drugs": [], "lab": null, "time_window": null, "negated": false})),
                criterion(2, "exclusion", "pregnancy", "Pregnant or nursing", &empty_slots()),
            ],
        }),
        json!({
            "trial_nct": "NCT00000002",
            "criteria": [
                criterion(0, "inclusion", "condition", "Diagnosis of diabetes",
                    &json!({"conditions": ["diabetes"], "drugs": [], "lab": null, "time_window": null, "negated": false})),
            ],
        }),
        json!({
            "trial_nct": "NCT00000003",
            "criteria": [
                criterion(0, "inclusion", "sex", "Female participants only", &empty_slots()),
                criterion(1, "inclusion", "lab_value", "Creatinine at or below 1.5 mg/dL",
                    &json!({"conditions": [], "drugs": [], "lab": {"name": "creatinine", "comparator": "<=", "threshold": 1.5, "unit": "mg/dL"}, "time_window": null, "negated": false})),
            ],
        }),
    ]
}

/// Builds the router over a fresh fixture.
fn test_app() -> (TempDir, Router) {
    let Fixture { dir, state } = Fixture::new();
    let app = router(Arc::new(ServerState::new(state, None, None)));
    (dir, app)
}

/// POSTs a JSON body to `/api/v1/match` and returns the status and JSON body.
async fn post_match(app: &Router, body: &Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/match")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("response body")
        .to_bytes();
    let value: Value = serde_json::from_slice(&bytes).expect("JSON response");
    (status, value)
}

/// Number of entries across the three verdict groups.
fn result_count(response: &Value) -> usize {
    ["likely_eligible", "possibly_eligible", "likely_ineligible"]
        .iter()
        .map(|group| {
            response
                .get(*group)
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum()
}

#[tokio::test]
async fn structured_only_request_is_rejected_with_400() {
    let (_dir, app) = test_app();
    for body in [
        json!({ "age_years": 45 }),
        json!({
            "age_years": 45,
            "sex": "female",
            "performance_status": 1,
            "pregnant": false,
            "labs": [{"name": "creatinine", "value": 1.0, "unit": "mg/dL"}],
        }),
        json!({ "conditions": ["  "], "medications": [""], "notes": "   " }),
    ] {
        let (status, response) = post_match(&app, &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} -> {response}");
        assert_eq!(response["error"], MISSING_SEARCH_TEXT_ERROR, "{body}");
        assert_eq!(response["safety"], SAFETY_STATEMENT, "{body}");
        assert!(
            response.get("likely_eligible").is_none(),
            "a rejected request must not return results: {body} -> {response}"
        );
    }
}

#[tokio::test]
async fn explicit_nct_ids_alone_are_accepted() {
    let (_dir, app) = test_app();
    let (status, response) = post_match(&app, &json!({ "nct_ids": ["NCT00000001"] })).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(result_count(&response), 1, "{response}");
    assert_eq!(response["safety"], SAFETY_STATEMENT, "{response}");
}

#[tokio::test]
async fn filter_only_free_text_is_rejected_with_400_not_500() {
    let (_dir, app) = test_app();
    // Free text that parses to no positive term or phrase (only a negation or
    // a metadata filter) cannot find candidate trials; the match endpoint
    // answers 400 like the search endpoint, not 500.
    for body in [
        json!({ "notes": "-placebo" }),
        json!({ "conditions": ["status:RECRUITING"] }),
    ] {
        let (status, response) = post_match(&app, &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} -> {response}");
        assert!(
            response["error"]
                .as_str()
                .is_some_and(|message| message.contains("positive search term")),
            "{body} -> {response}"
        );
        assert_eq!(response["safety"], SAFETY_STATEMENT, "{body}");
    }
}

#[tokio::test]
async fn free_text_only_requests_are_accepted() {
    let (_dir, app) = test_app();
    for body in [
        json!({ "conditions": ["breast cancer"] }),
        json!({ "medications": ["metformin"] }),
        json!({ "notes": "45 year old with breast cancer" }),
    ] {
        let (status, response) = post_match(&app, &body).await;
        assert_eq!(status, StatusCode::OK, "{body} -> {response}");
        assert_eq!(response["safety"], SAFETY_STATEMENT, "{body}");
        assert!(result_count(&response) > 0, "{body} -> {response}");
    }

    // Notes text stays the source of extraction on a notes-only request.
    let (status, response) =
        post_match(&app, &json!({ "notes": "45 year old with breast cancer" })).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert!(
        response["extracted"]
            .as_array()
            .is_some_and(|fields| !fields.is_empty()),
        "{response}"
    );
}
