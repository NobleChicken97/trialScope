//! Shared test fixtures: a tiny on-disk index, attribute columns and document
//! store built in a temporary directory.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use browspriv_indexer::attributes::AttributesBuilder;
use browspriv_indexer::builder::{IndexBuilder, IndexConfig};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::rules::RULES_FILE;
use crate::state::{AppState, INDEX_MANIFEST_FILE};
use crate::swap::ServerState;

/// Default empty slots of a fixture criterion.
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
pub(crate) fn tiny_rules() -> Vec<Value> {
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
                criterion(1, "exclusion", "age", "Age 18 to 65 years", &empty_slots()),
            ],
        }),
        json!({
            "trial_nct": "NCT00000003",
            "criteria": [
                criterion(0, "inclusion", "sex", "Female participants only", &empty_slots()),
                criterion(1, "inclusion", "lab_value", "Creatinine at or below 1.5 mg/dL",
                    &json!({"conditions": [], "drugs": [], "lab": {"name": "creatinine", "comparator": "<=", "threshold": 1.5, "unit": "mg/dL"}, "time_window": null, "negated": false})),
                criterion(2, "inclusion", "stage", "Stage II disease", &empty_slots()),
                criterion(3, "inclusion", "prior_treatment", "Prior chemotherapy", &empty_slots()),
            ],
        }),
    ]
}

/// Three small trials covering two conditions, three statuses and one
/// intervention.
pub(crate) fn tiny_docs() -> Vec<Value> {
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
            "references": [
                {"pmid": "28967708", "type": "BACKGROUND"},
                {"pmid": "36778595", "type": "RESULT"},
                {"pmid": "12345678", "type": null},
            ],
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

/// Builds a state over the default three-document fixture.
pub(crate) fn test_state() -> (TempDir, Arc<AppState>) {
    state_from_docs(&tiny_docs())
}

/// Admin token used by [`swap_fixture`].
pub(crate) const TEST_ADMIN_TOKEN: &str = "test-admin-token";

/// Two-tree reranker model over the 11-feature serving contract: the first
/// tree splits on `bm25_score` (f0), the second on `doc_length` (f6).
pub(crate) const TEST_MODEL: &str = "\
tree
version=v4
num_class=1
num_tree_per_iteration=1
max_feature_idx=10
objective=lambdarank
feature_names=bm25_score term_contrib_0 term_contrib_1 term_contrib_2 term_contrib_3 term_contrib_4 doc_length term_match_count query_length term_match_ratio doc_length_rank
Tree=0
num_leaves=2
split_feature=0
threshold=1.0
decision_type=2
left_child=-1
right_child=-2
leaf_value=-1.0 2.0
leaf_weight=1
leaf_count=1
Tree=1
num_leaves=2
split_feature=6
threshold=8.0
decision_type=2
left_child=-1
right_child=-2
leaf_value=0.5 -0.5
leaf_weight=1
leaf_count=1
end of trees

end of model
";

/// Writes the document store and the parsed rules under `root`, returning
/// their directories.
fn write_store_and_rules(root: &Path, docs: &[Value], rules: &[Value]) -> (PathBuf, PathBuf) {
    let store_dir = root.join("store");
    let rules_dir = root.join("rules");
    fs::create_dir_all(&store_dir).expect("store directory");
    fs::create_dir_all(&rules_dir).expect("rules directory");

    let mut encoder = zstd::stream::write::Encoder::new(
        File::create(store_dir.join("docs.jsonl.zst")).expect("document store"),
        3,
    )
    .expect("zstd encoder");
    for doc in docs {
        writeln!(
            encoder,
            "{}",
            serde_json::to_string(doc).expect("serialized record")
        )
        .expect("document line");
    }
    encoder.finish().expect("zstd finish");

    // The real store ships the NCT id -> doc id map beside the records; the
    // loader rebuilds the same map from line order, so write it here too
    // (sorted keys, as the ingest pipeline does).
    let nct_index: std::collections::BTreeMap<&str, usize> = docs
        .iter()
        .enumerate()
        .map(|(id, doc)| {
            (
                doc.get("nct_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                id,
            )
        })
        .collect();
    let mut encoder = zstd::stream::write::Encoder::new(
        File::create(store_dir.join("nct_index.json.zst")).expect("nct index"),
        3,
    )
    .expect("zstd encoder");
    write!(
        encoder,
        "{}",
        serde_json::to_string(&nct_index).expect("nct index JSON")
    )
    .expect("nct index written");
    encoder.finish().expect("zstd finish");

    let mut encoder = zstd::stream::write::Encoder::new(
        File::create(rules_dir.join(RULES_FILE)).expect("rules file"),
        3,
    )
    .expect("zstd encoder");
    for rule in rules {
        writeln!(
            encoder,
            "{}",
            serde_json::to_string(rule).expect("serialized rule")
        )
        .expect("rules line");
    }
    encoder.finish().expect("zstd finish");

    (store_dir, rules_dir)
}

/// Builds one index version for `docs` with a manifest naming `index_version`.
fn write_index(index_dir: &Path, docs: &[Value], index_version: &str) {
    let mut builder =
        IndexBuilder::create(index_dir, IndexConfig::new(100)).expect("index builder");
    for (id, doc) in docs.iter().enumerate() {
        builder
            .add_document(u32::try_from(id).expect("document id"), doc)
            .expect("document added");
    }
    let summary = builder.finish().expect("index finished");

    let mut attributes = AttributesBuilder::new();
    for doc in docs {
        attributes.push(doc);
    }
    attributes.finish(index_dir).expect("attributes");

    fs::write(
        index_dir.join(INDEX_MANIFEST_FILE),
        format!(
            "format=browspriv-index-manifest\nindex_version={index_version}\ndoc_count={}\nsegment_count={}\nterm_count={}\n",
            docs.len(),
            summary.segments.len(),
            summary.stats.terms
        ),
    )
    .expect("manifest");
}

/// Builds an on-disk index, attributes and document store for `docs` and
/// loads the server state from them.
pub(crate) fn state_from_docs(docs: &[Value]) -> (TempDir, Arc<AppState>) {
    state_from_docs_and_rules(docs, &tiny_rules())
}

/// Builds an on-disk index, attributes and document store for `docs` with
/// `rules` as the parsed-rules file, and loads the server state from them.
pub(crate) fn state_from_docs_and_rules(
    docs: &[Value],
    rules: &[Value],
) -> (TempDir, Arc<AppState>) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let (store_dir, rules_dir) = write_store_and_rules(dir.path(), docs, rules);
    let index_dir = dir.path().join("index");
    write_index(&index_dir, docs, "test");

    let state = AppState::load_with_ranking(
        &index_dir,
        &store_dir,
        &rules_dir,
        crate::ranking::RankingConfig::default(),
    )
    .expect("server state");
    (dir, Arc::new(state))
}

/// Builds the default fixture state with a reranker parsed from `model` (a
/// `LightGBM` text dump) attached.
pub(crate) fn state_from_docs_reranked(docs: &[Value], model: &str) -> (TempDir, Arc<AppState>) {
    let (dir, state) = state_from_docs(docs);
    let model = browspriv_engine::rerank::Model::parse(model).expect("test model");
    let state = Arc::try_unwrap(state)
        .expect("unique state")
        .with_reranker(Some(Arc::new(model)));
    (dir, Arc::new(state))
}

/// Two index versions (`A` and `B`) over one document store, a `CURRENT`
/// pointer naming `A`, and a shared server state with admin reload enabled.
pub(crate) fn swap_fixture() -> (TempDir, Arc<ServerState>, PathBuf) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let docs = tiny_docs();
    let (store_dir, rules_dir) = write_store_and_rules(dir.path(), &docs, &tiny_rules());
    let indexes = dir.path().join("indexes");
    write_index(&indexes.join("vA"), &docs, "A");
    write_index(&indexes.join("vB"), &docs, "B");
    let pointer = indexes.join("CURRENT");
    fs::write(&pointer, "vA\n").expect("pointer");

    let state = AppState::load_with_ranking(
        indexes.join("vA"),
        &store_dir,
        &rules_dir,
        crate::ranking::RankingConfig::default(),
    )
    .expect("server state");
    let shared = Arc::new(ServerState::new(
        Arc::new(state),
        Some(pointer.clone()),
        Some(TEST_ADMIN_TOKEN.to_owned()),
    ));
    (dir, shared, pointer)
}
