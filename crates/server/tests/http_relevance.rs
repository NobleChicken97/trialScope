//! HTTP-level relevance parity: served `/api/v1/search` versus the offline
//! evaluator's ranking over the same judged corpus.
//!
//! The release-gate numbers are produced by `beir_eval` over
//! `engine::InMemoryIndex`, while users are served by the server's
//! `Retriever` over on-disk segment postings. This test builds the trimmed
//! judged BEIR corpus into a real segment index, starts the server router in
//! process (no socket, `tower::ServiceExt::oneshot`, like `http_fuzz`), sends
//! every judged query through `GET /api/v1/search`, writes a TREC run and
//! compares the first ten corpus ids with the offline ranking built by the
//! engine's `Bm25f` over the same documents.
//!
//! Two comparisons are made, both strict:
//!
//! 1. `judged_fixture_http_ranking_matches_the_offline_evaluator` reproduces
//!    `beir_eval` exactly: documents and queries are tokenized with
//!    `browspriv_engine::tokenize` (the evaluator's analyzer) and a repeated
//!    query term is scored once, the rule the served `Retriever` applies.
//!    This is the audit's question, "does the served path rank like the
//!    evaluated path". It failed before the analyzers were unified; see
//!    `docs/logs/CP-PARITY.md` for the report and the resolution.
//! 2. `analyzer_aligned_http_ranking_matches_the_engine_scorer` builds its
//!    reference through `browspriv_indexer::for_each_token`, the adapter the
//!    segment builder itself calls. With one analyzer the two references are
//!    the same by construction; keeping this test makes the adapter, not only
//!    `engine::tokenize`, prove itself against the served path on a real
//!    corpus.
//!
//! Both tests build about 300 documents per collection in a temporary
//! directory; nothing under `data/` is read and no fixture is modified.
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use browspriv_engine::planning::{self, TermPolicy};
use browspriv_engine::{AnalyzerConfig, Bm25Params, Bm25f, InMemoryIndex, tokenize_with};
use browspriv_indexer::attributes::AttributesBuilder;
use browspriv_indexer::builder::{IndexBuilder, IndexConfig};
use browspriv_indexer::for_each_token;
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

/// Judged collections exercised by the release gates.
const COLLECTIONS: [&str; 2] = ["nfcorpus", "scifact"];
/// Rank depth compared and written to the run files.
const K: usize = 10;
/// BM25F weights matching `RankingConfig::default()`: title 2, body 1,
/// every other field 0 (the BEIR fixture has title and text only).
const BEIR_WEIGHTS: [f32; 8] = [2.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
/// Where TREC run files are written, relative to the workspace root.
const REPORT_DIR: &str = "target/gates/http-relevance";

/// One corpus document in both the BEIR and the parsed-store shape.
struct FixtureDoc {
    /// BEIR corpus id (`_id`), used as the trial id in the store.
    corpus_id: String,
    /// Title text.
    title: String,
    /// Body text.
    text: String,
    /// Parsed-store record handed to the index builder.
    record: Value,
}

/// One judged query.
struct FixtureQuery {
    /// Query id.
    id: String,
    /// Query text.
    text: String,
}

/// One qrel row.
struct Judgment {
    /// Judged corpus id.
    corpus_id: String,
    /// Relevance grade.
    grade: u32,
}

/// The three input files of one judged collection.
struct Collection {
    /// Collection name (the fixture directory).
    name: &'static str,
    /// Corpus documents in file order (the document-id order).
    docs: Vec<FixtureDoc>,
    /// Queries in file order.
    queries: Vec<FixtureQuery>,
    /// Qrels keyed by query id.
    qrels: HashMap<String, Vec<Judgment>>,
}

/// Served and reference top-k for every query of one collection.
struct Parity {
    /// Served `(corpus_id, score)` lists in query order.
    served: Vec<Vec<(String, f64)>>,
    /// Reference `(corpus_id, score)` lists in query order.
    reference: Vec<Vec<(String, f32)>>,
    /// Queries whose ordered ids differ.
    differing: usize,
    /// Of those, queries with the same set in a different order.
    order_only: usize,
    /// Ranks whose served and reference scores differ by more than 1e-5.
    score_mismatches: usize,
    /// Largest absolute score difference on a rank both paths agree on.
    max_score_delta: f64,
    /// First five divergences, rendered for the report.
    details: String,
}

/// Workspace root, derived from the server manifest directory.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Reads one JSONL line as a value.
fn read_json_line(line: &str, path: &Path, number: usize) -> Value {
    serde_json::from_str(line)
        .unwrap_or_else(|error| panic!("{}:{number}: {error}", path.display()))
}

/// Reads every non-blank JSON line of a file.
fn read_jsonl(path: &Path) -> Vec<Value> {
    let reader = BufReader::new(File::open(path).unwrap_or_else(|error| {
        panic!("cannot open {}: {error}", path.display());
    }));
    let mut values = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line.expect("read line");
        if !line.trim().is_empty() {
            values.push(read_json_line(&line, path, index + 1));
        }
    }
    values
}

/// Loads one trimmed BEIR collection.
fn load_collection(name: &'static str) -> Collection {
    let dir = workspace_root().join("fixtures/judged").join(name);
    let docs = read_jsonl(&dir.join("corpus.jsonl"))
        .into_iter()
        .map(|value| {
            let corpus_id = value["_id"].as_str().expect("corpus _id").to_owned();
            let title = value["title"].as_str().unwrap_or_default().to_owned();
            let text = value["text"].as_str().unwrap_or_default().to_owned();
            let record = json!({
                "nct_id": corpus_id,
                "brief_title": title,
                "summary": text,
                "snapshot_date": "2026-12-06",
            });
            FixtureDoc {
                corpus_id,
                title,
                text,
                record,
            }
        })
        .collect();
    let queries = read_jsonl(&dir.join("queries.jsonl"))
        .into_iter()
        .map(|value| FixtureQuery {
            id: value["_id"].as_str().expect("query _id").to_owned(),
            text: value["text"].as_str().unwrap_or_default().to_owned(),
        })
        .collect();
    let mut qrels: HashMap<String, Vec<Judgment>> = HashMap::new();
    let qrels_path = dir.join("qrels.tsv");
    let reader = BufReader::new(File::open(&qrels_path).expect("qrels file"));
    for (index, line) in reader.lines().enumerate() {
        let line = line.expect("qrels line");
        if index == 0 && line.starts_with("query-id") {
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let query_id = parts.next().expect("qrel query id");
        let corpus_id = parts.next().expect("qrel corpus id");
        let grade: u32 = parts
            .next()
            .expect("qrel grade")
            .parse()
            .expect("numeric qrel grade");
        qrels
            .entry(query_id.to_owned())
            .or_default()
            .push(Judgment {
                corpus_id: corpus_id.to_owned(),
                grade,
            });
    }
    Collection {
        name,
        docs,
        queries,
        qrels,
    }
}

/// Writes JSON values as one zstd line each.
fn write_zstd_lines(path: &Path, values: &[Value]) {
    let mut encoder = zstd::stream::write::Encoder::new(File::create(path).expect("store file"), 3)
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

/// Builds the on-disk index, attributes, store and empty rules for `docs`,
/// then loads the server state.
fn build_server_state(docs: &[FixtureDoc]) -> (TempDir, Arc<AppState>) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let index_dir = dir.path().join("index");
    let store_dir = dir.path().join("store");
    let rules_dir = dir.path().join("rules");
    fs::create_dir_all(&store_dir).expect("store directory");
    fs::create_dir_all(&rules_dir).expect("rules directory");
    let records: Vec<Value> = docs.iter().map(|doc| doc.record.clone()).collect();
    write_zstd_lines(&store_dir.join("docs.jsonl.zst"), &records);
    write_zstd_lines(&rules_dir.join("rules.jsonl.zst"), &[]);
    let mut builder =
        IndexBuilder::create(&index_dir, IndexConfig::new(1_000_000)).expect("index builder");
    for (id, doc) in docs.iter().enumerate() {
        builder
            .add_document(u32::try_from(id).expect("document id"), &doc.record)
            .expect("document added");
    }
    let summary = builder.finish().expect("index finished");
    let mut attributes = AttributesBuilder::new();
    for doc in docs {
        attributes.push(&doc.record);
    }
    attributes.finish(&index_dir).expect("attributes");
    fs::write(
        index_dir.join(INDEX_MANIFEST_FILE),
        format!(
            "format=browspriv-index-manifest\nindex_version=parity\ndoc_count={}\nsegment_count={}\nterm_count={}\n",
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

/// Builds the router with a limiter wide enough for the whole query set.
fn build_router(state: Arc<AppState>) -> Router {
    let config = ServerConfig {
        limiter: Arc::new(RateLimiter::new(1_000_000.0, 1_000_000)),
        logger: Logger::default(),
    };
    router_with_config(Arc::new(ServerState::new(state, None, None)), config)
}

/// Percent-encodes a query value, keeping only RFC 3986 unreserved bytes.
fn percent_encode(input: &str) -> String {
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

/// Sends one search request through the router and returns
/// `(corpus_id, score)` for the served top-k.
async fn http_search(app: &Router, query: &str, k: usize) -> Vec<(String, f64)> {
    let uri = format!(
        "/api/v1/search?q={}&k={k}&expand=off",
        percent_encode(query)
    );
    let request = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("infallible service");
    assert_eq!(response.status(), StatusCode::OK, "query {query:?}");
    let body = response
        .into_body()
        .collect()
        .await
        .expect("response body")
        .to_bytes();
    let value: Value = serde_json::from_slice(&body).expect("JSON search response");
    value["results"]
        .as_array()
        .expect("results array")
        .iter()
        .map(|result| {
            (
                result["nct_id"].as_str().expect("nct_id").to_owned(),
                result["score"].as_f64().expect("score"),
            )
        })
        .collect()
}

/// Applies the served query planner to `terms`.
///
/// The server plans plain query terms with the engine's `plan_terms` using
/// the segment dictionaries; this reference supplies the same quantities
/// from the in-memory index. The judged fixtures have fewer than 1,000
/// documents, so only the stopword rule is active and the field count does
/// not affect the decision.
fn planned_terms(index: &InMemoryIndex, terms: &[String], fields: &[u8]) -> Vec<String> {
    let volume = |term: &str| -> u64 {
        fields
            .iter()
            .map(|&field| {
                u64::try_from(index.field_postings(field, term).len()).unwrap_or(u64::MAX)
            })
            .sum()
    };
    planning::plan_terms(
        terms,
        u32::try_from(index.doc_count()).unwrap_or(u32::MAX),
        fields.len(),
        TermPolicy::default(),
        volume,
    )
    .terms
}

/// Builds the `beir_eval` reference: `InMemoryIndex::add_document_fields`
/// tokenizes with `engine::tokenize`, the evaluator's analyzer, and the
/// query terms are deduplicated the way `beir_eval` and the served
/// `Retriever` do (a repeated term is scored once).
fn offline_reference(
    docs: &[FixtureDoc],
    queries: &[FixtureQuery],
    k: usize,
) -> Vec<Vec<(String, f32)>> {
    let mut index = InMemoryIndex::new();
    for (id, doc) in docs.iter().enumerate() {
        let mut fields: Vec<(u8, &str)> = Vec::new();
        if !doc.title.trim().is_empty() {
            fields.push((0, doc.title.as_str()));
        }
        if !doc.text.trim().is_empty() {
            fields.push((2, doc.text.as_str()));
        }
        index.add_document_fields(u32::try_from(id).expect("document id"), &fields);
    }
    let scorer = Bm25f::new(&index, Bm25Params::default(), BEIR_WEIGHTS.to_vec());
    queries
        .iter()
        .map(|query| {
            let mut seen: HashSet<String> = HashSet::new();
            let terms: Vec<String> = tokenize_with(&query.text, &AnalyzerConfig::NONE)
                .into_iter()
                .map(|token| token.term.into_owned())
                .filter(|term| seen.insert(term.clone()))
                .collect();
            let terms = planned_terms(&index, &terms, &[0, 2]);
            scorer
                .search(&terms, k)
                .into_iter()
                .map(|hit| (docs[hit.doc_id as usize].corpus_id.clone(), hit.score))
                .collect()
        })
        .collect()
}

/// Normalizes text to the indexer's analyzer: the engine tokenizer's terms
/// (biomedical joiners kept), joined by single spaces so the engine
/// tokenizer re-reads exactly the same terms.
fn indexer_normalized(text: &str) -> String {
    let mut tokens = Vec::new();
    for_each_token(text, |token| tokens.push(token.to_owned()));
    tokens.join(" ")
}

/// Builds the analyzer-aligned reference: the same field text and query
/// terms the server indexes and parses, scored by the engine's `Bm25f`.
fn analyzer_aligned_reference(
    docs: &[FixtureDoc],
    queries: &[FixtureQuery],
    k: usize,
) -> Vec<Vec<(String, f32)>> {
    let mut index = InMemoryIndex::new();
    for (id, doc) in docs.iter().enumerate() {
        let title = indexer_normalized(&doc.title);
        let text = indexer_normalized(&doc.text);
        let mut fields: Vec<(u8, &str)> = Vec::new();
        if !title.is_empty() {
            fields.push((0, title.as_str()));
        }
        if !text.is_empty() {
            fields.push((2, text.as_str()));
        }
        index.add_document_fields(u32::try_from(id).expect("document id"), &fields);
    }
    let scorer = Bm25f::new(&index, Bm25Params::default(), BEIR_WEIGHTS.to_vec());
    queries
        .iter()
        .map(|query| {
            let mut terms: Vec<String> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            // The server scores a repeated term once (`seen_terms`).
            for_each_token(&query.text, |token| {
                if seen.insert(token.to_owned()) {
                    terms.push(token.to_owned());
                }
            });
            let terms = planned_terms(&index, &terms, &[0, 2]);
            scorer
                .search(&terms, k)
                .into_iter()
                .map(|hit| (docs[hit.doc_id as usize].corpus_id.clone(), hit.score))
                .collect()
        })
        .collect()
}

/// nDCG@k with raw grades and `log2(rank + 1)`, the `python/eval` formula.
fn ndcg(run: &[String], qrels: &[Judgment], k: usize) -> f64 {
    let grades: HashMap<&str, u32> = qrels
        .iter()
        .map(|judgment| (judgment.corpus_id.as_str(), judgment.grade))
        .collect();
    let mut dcg = 0.0_f64;
    for (rank, doc_id) in run.iter().take(k).enumerate() {
        let grade = f64::from(*grades.get(doc_id.as_str()).unwrap_or(&0));
        let position = f64::from(u32::try_from(rank + 1).expect("rank fits u32"));
        dcg += grade / (position + 1.0).log2();
    }
    let mut ideal: Vec<u32> = qrels.iter().map(|judgment| judgment.grade).collect();
    ideal.sort_unstable_by(|left, right| right.cmp(left));
    let mut idcg = 0.0_f64;
    for (rank, grade) in ideal.iter().take(k).enumerate() {
        let position = f64::from(u32::try_from(rank + 1).expect("rank fits u32"));
        idcg += f64::from(*grade) / (position + 1.0).log2();
    }
    if idcg > 0.0 { dcg / idcg } else { 0.0 }
}

/// Writes a TREC run for one collection.
fn write_run(path: &Path, collection: &Collection, runs: &[Vec<(String, f64)>], tag: &str) {
    fs::create_dir_all(path.parent().expect("run parent")).expect("run directory");
    let mut out = File::create(path).expect("run file");
    for (query, run) in collection.queries.iter().zip(runs) {
        for (rank, (doc_id, score)) in run.iter().enumerate() {
            writeln!(
                out,
                "{} Q0 {} {} {:.6} {tag}",
                query.id,
                doc_id,
                rank + 1,
                score
            )
            .expect("run line");
        }
    }
}

/// Runs every query through the server and compares it with `reference`.
async fn collect_parity(collection: &Collection, reference: Vec<Vec<(String, f32)>>) -> Parity {
    let (_dir, state) = build_server_state(&collection.docs);
    let app = build_router(state);
    let mut served = Vec::with_capacity(collection.queries.len());
    let mut differing = 0_usize;
    let mut order_only = 0_usize;
    let mut score_mismatches = 0_usize;
    let mut max_score_delta = 0.0_f64;
    let mut details = String::new();
    for (index, query) in collection.queries.iter().enumerate() {
        let results = http_search(&app, &query.text, K).await;
        for (served_hit, reference_hit) in results.iter().zip(&reference[index]) {
            if served_hit.0 == reference_hit.0 {
                let delta = (served_hit.1 - f64::from(reference_hit.1)).abs();
                max_score_delta = max_score_delta.max(delta);
                if delta > 1e-5 {
                    score_mismatches += 1;
                }
            }
        }
        let served_ids: Vec<String> = results.iter().map(|(id, _)| id.clone()).collect();
        let reference_ids: Vec<String> =
            reference[index].iter().map(|(id, _)| id.clone()).collect();
        if served_ids != reference_ids {
            differing += 1;
            let served_set: HashSet<&String> = served_ids.iter().collect();
            let reference_set: HashSet<&String> = reference_ids.iter().collect();
            if served_set == reference_set {
                order_only += 1;
            }
            if differing <= 5 {
                writeln!(
                    details,
                    "query {} {:?}\n  served:  {served_ids:?}\n  offline: {reference_ids:?}",
                    query.id, query.text
                )
                .expect("write to string");
            }
        }
        served.push(results);
    }
    Parity {
        served,
        reference,
        differing,
        order_only,
        score_mismatches,
        max_score_delta,
        details,
    }
}

/// Mean nDCG@10 of a run over the judged queries.
fn mean_ndcg(collection: &Collection, runs: &[Vec<(String, f64)>]) -> f64 {
    let mut total = 0.0_f64;
    let mut judged = 0_usize;
    for (query, run) in collection.queries.iter().zip(runs) {
        let Some(qrels) = collection.qrels.get(&query.id) else {
            continue;
        };
        let ids: Vec<String> = run.iter().map(|(id, _)| id.clone()).collect();
        total += ndcg(&ids, qrels, K);
        judged += 1;
    }
    if judged == 0 {
        0.0
    } else {
        let count = f64::from(u32::try_from(judged).expect("judged count fits u32"));
        total / count
    }
}

/// Writes both TREC runs and prints the nDCG of each for one collection.
fn record_runs(collection: &Collection, parity: &Parity, suite: &str) -> (f64, f64) {
    let root = workspace_root().join(REPORT_DIR).join(suite);
    let reference: Vec<Vec<(String, f64)>> = parity
        .reference
        .iter()
        .map(|run| {
            run.iter()
                .map(|(id, score)| (id.clone(), f64::from(*score)))
                .collect()
        })
        .collect();
    write_run(
        &root.join(format!("{}.served.run", collection.name)),
        collection,
        &parity.served,
        "http",
    );
    write_run(
        &root.join(format!("{}.offline.run", collection.name)),
        collection,
        &reference,
        "offline",
    );
    let served = mean_ndcg(collection, &parity.served);
    let offline = mean_ndcg(collection, &reference);
    println!(
        "{}: served nDCG@10 {served:.6}, offline nDCG@10 {offline:.6}, \
         {} queries, {} differing ({} order-only), max score delta {:.9}",
        collection.name,
        collection.queries.len(),
        parity.differing,
        parity.order_only,
        parity.max_score_delta
    );
    (served, offline)
}

/// The audit question: does the served path rank like `beir_eval`?
///
/// The segment builder indexes, and `beir_eval` scores, the same
/// `engine::tokenize` terms, and both score a repeated query term once. The
/// ranked ids therefore have to be identical for every judged query; the
/// report that motivated the unification is `docs/logs/CP-PARITY.md`.
#[tokio::test]
async fn judged_fixture_http_ranking_matches_the_offline_evaluator() {
    let mut failures = Vec::new();
    for name in COLLECTIONS {
        let collection = load_collection(name);
        let reference = offline_reference(&collection.docs, &collection.queries, K);
        let parity = collect_parity(&collection, reference).await;
        let (served, offline) = record_runs(&collection, &parity, "offline");
        if parity.differing > 0 {
            failures.push(format!(
                "{}: served nDCG@10 {served:.6} vs offline {offline:.6}; {} queries, \
                 {} differ ({} order-only)\n{}",
                collection.name,
                collection.queries.len(),
                parity.differing,
                parity.order_only,
                parity.details
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "served /api/v1/search ranking differs from the offline evaluator:\n{}",
        failures.join("\n")
    );
}

/// Builds its reference through the indexer's tokenizer adapter
/// (`for_each_token`, which delegates to `engine::tokenize`), so the adapter
/// the segment builder uses is exercised against the served path on a real
/// corpus. A second analyzer cannot slip back in without failing this test.
#[tokio::test]
async fn analyzer_aligned_http_ranking_matches_the_engine_scorer() {
    for name in COLLECTIONS {
        let collection = load_collection(name);
        let reference = analyzer_aligned_reference(&collection.docs, &collection.queries, K);
        let parity = collect_parity(&collection, reference).await;
        let (served, offline) = record_runs(&collection, &parity, "aligned");
        assert_eq!(
            parity.differing, 0,
            "{}: analyzer-aligned rankings differ (served nDCG {served:.6}, \
             offline {offline:.6}, {} order-only)\n{}",
            collection.name, parity.order_only, parity.details
        );
        assert_eq!(
            parity.score_mismatches, 0,
            "{}: analyzer-aligned scores differ at {} ranks (max delta {:.9})",
            collection.name, parity.score_mismatches, parity.max_score_delta
        );
    }
}
