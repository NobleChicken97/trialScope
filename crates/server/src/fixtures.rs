//! Shared test fixtures: a tiny on-disk index, attribute columns and document
//! store built in a temporary directory.

use std::fs::{self, File};
use std::io::Write as _;
use std::sync::Arc;

use browspriv_indexer::attributes::AttributesBuilder;
use browspriv_indexer::builder::{IndexBuilder, IndexConfig};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::state::{AppState, INDEX_MANIFEST_FILE};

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

/// Builds an on-disk index, attributes and document store for `docs` and
/// loads the server state from them.
pub(crate) fn state_from_docs(docs: &[Value]) -> (TempDir, Arc<AppState>) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let index_dir = dir.path().join("index");
    let store_dir = dir.path().join("store");
    fs::create_dir_all(&store_dir).expect("store directory");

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

    let mut builder =
        IndexBuilder::create(&index_dir, IndexConfig::new(100)).expect("index builder");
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
    attributes.finish(&index_dir).expect("attributes");

    fs::write(
        index_dir.join(INDEX_MANIFEST_FILE),
        format!(
            "format=browspriv-index-manifest\nindex_version=test\ndoc_count={}\nsegment_count={}\nterm_count={}\n",
            docs.len(),
            summary.segments.len(),
            summary.stats.terms
        ),
    )
    .expect("manifest");

    let state = AppState::load(&index_dir, &store_dir).expect("server state");
    (dir, Arc::new(state))
}
