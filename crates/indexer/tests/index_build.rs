//! End-to-end tests for the checkpoint-5 index builder and attribute columns:
//! tiny-set round-trip, multi-segment flushing, attribute round-trip and
//! byte-level determinism.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use browspriv_indexer::SegmentReader;
use browspriv_indexer::attributes::{
    ATTRIBUTES_FILE, Attributes, AttributesBuilder, PHASE_1, PHASE_2, PHASE_3, PHASE_NA, SEX_ALL,
    SEX_FEMALE, SEX_MALE, STATUS_COMPLETED, STATUS_RECRUITING, STATUS_UNKNOWN, days_since_epoch,
};
use browspriv_indexer::builder::{BuildError, IndexBuilder, IndexConfig, SEGMENTS_DIR};
use browspriv_indexer::segment::SegmentManifest;
use serde_json::{Value, json};

/// Creates (and empties) a per-test directory under the cargo temp dir.
fn test_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("index-build")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test directory");
    dir
}

/// Three hand-written records covering strings, lists, nulls and every
/// attribute column.
fn sample_docs() -> Vec<Value> {
    vec![
        json!({
            "nct_id": "NCT00000001",
            "brief_title": "Breast Cancer Trial",
            "official_title": "Tamoxifen in Breast Cancer",
            "summary": "A study of tamoxifen.",
            "description": null,
            "conditions": ["Breast Cancer", "Obesity"],
            "interventions": [{"type": "DRUG", "name": "Tamoxifen"}],
            "eligibility_text": "Inclusion: adults with breast cancer.",
            "mesh_conditions": [{"id": null, "term": "Breast Neoplasms"}],
            "min_age": 3650,
            "max_age": null,
            "sex": "FEMALE",
            "status": "RECRUITING",
            "phase": "PHASE2,PHASE3",
            "start_date": "2020-03-15",
            "enrollment": 120
        }),
        json!({
            "nct_id": "NCT00000002",
            "brief_title": "Diabetes Prevention Study",
            "summary": "Lifestyle intervention for obesity.",
            "conditions": ["Obesity"],
            "interventions": [{"name": "Metformin"}],
            "eligibility_text": "Exclusion: type 1 diabetes.",
            "mesh_conditions": [{"term": "Diabetes Mellitus"}],
            "min_age": null,
            "max_age": 21915,
            "sex": "MALE",
            "status": "COMPLETED",
            "phase": "PHASE1",
            "start_date": "1999",
            "enrollment": null
        }),
        json!({
            "nct_id": "NCT00000003",
            "brief_title": "Breast Cancer Prevention",
            "summary": null,
            "conditions": [],
            "interventions": [],
            "eligibility_text": null,
            "mesh_conditions": [],
            "min_age": 6570,
            "max_age": 29220,
            "sex": "ALL",
            "status": "UNKNOWN",
            "phase": "NA",
            "start_date": "2010-07",
            "enrollment": 50
        }),
    ]
}

/// Builds `docs` into `dir` and returns the summary.
fn build(dir: &Path, docs: &[Value], memory_postings: usize) -> browspriv_indexer::IndexSummary {
    let mut builder =
        IndexBuilder::create(dir, IndexConfig::new(memory_postings)).expect("create builder");
    for (doc_id, doc) in docs.iter().enumerate() {
        builder
            .add_document(u32::try_from(doc_id).expect("doc id fits u32"), doc)
            .expect("add document");
    }
    builder.finish().expect("finish build")
}

/// Writes the attribute columns of `docs` below `dir`.
fn build_attributes(dir: &Path, docs: &[Value]) {
    let mut builder = AttributesBuilder::new();
    for doc in docs {
        builder.push(doc);
    }
    builder.finish(dir).expect("finish attributes");
}

/// Merges every segment's postings into one term map, preserving doc order.
fn all_postings(dir: &Path) -> BTreeMap<String, Vec<(u32, u32)>> {
    let segments_dir = dir.join(SEGMENTS_DIR);
    let mut names: Vec<PathBuf> = fs::read_dir(&segments_dir)
        .expect("read segments directory")
        .map(|entry| entry.expect("segment entry").path())
        .collect();
    names.sort();
    let mut merged: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    for name in names {
        let reader = SegmentReader::open(&name).expect("open segment");
        for entry in reader.terms() {
            let postings = reader.postings(&entry.term).expect("read postings");
            merged
                .entry(entry.term.clone())
                .or_default()
                .extend(postings);
        }
    }
    merged
}

/// Recursively reads every file below `root` into a path-keyed snapshot.
fn dir_snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut snapshot = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path below root")
                    .to_path_buf();
                snapshot.insert(relative, fs::read(&path).expect("read file"));
            }
        }
    }
    snapshot
}

/// Twelve generated records with enough tokens to force many small segments.
fn generated_docs(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "nct_id": format!("NCT{index:08}"),
                "brief_title": format!("Trial {index} of compound-{index} for condition-{}", index % 7),
                "summary": "alpha beta gamma delta epsilon zeta eta theta",
                "conditions": [format!("Condition {}", index % 5)],
                "interventions": [{"type": "DRUG", "name": format!("Drug {}", index % 3)}],
                "eligibility_text": "adults with measurable disease",
                "min_age": index * 365,
                "max_age": null,
                "sex": "ALL",
                "status": "RECRUITING",
                "phase": "PHASE2",
                "start_date": "2020-01-01",
                "enrollment": index + 1,
            })
        })
        .collect()
}

#[test]
fn tiny_set_round_trips_through_segments() {
    let dir = test_dir("tiny");
    let docs = sample_docs();
    let summary = build(&dir, &docs, 1_000_000);

    assert_eq!(summary.stats.docs, 3);
    assert_eq!(summary.segments.len(), 1);
    assert_eq!(
        summary.stats.field_stats[&browspriv_indexer::Field::BriefTitle].docs,
        3
    );
    assert_eq!(
        summary.stats.field_stats[&browspriv_indexer::Field::BriefTitle].total_length,
        9
    );

    let reader =
        SegmentReader::open(dir.join(SEGMENTS_DIR).join("seg-000000")).expect("open segment");
    assert_eq!(reader.doc_count(), 3);
    assert_eq!(
        reader.postings("0:breast").expect("read"),
        vec![(0, 1), (2, 1)]
    );
    assert_eq!(reader.postings("2:tamoxifen").expect("read"), vec![(0, 1)]);
    assert_eq!(reader.postings("5:tamoxifen").expect("read"), vec![(0, 1)]);
    assert_eq!(reader.postings("7:breast").expect("read"), vec![(0, 1)]);
    assert_eq!(
        reader.postings("4:obesity").expect("read"),
        vec![(0, 1), (1, 1)]
    );
    assert_eq!(reader.postings("6:diabetes").expect("read"), vec![(1, 1)]);
    assert_eq!(reader.term("0:missing"), None);
}

#[test]
fn builder_stores_positions_for_selected_fields() {
    let dir = test_dir("positions");
    let docs = sample_docs();
    build(&dir, &docs, 1_000_000);

    let segment_dir = dir.join(SEGMENTS_DIR).join("seg-000000");
    let reader = SegmentReader::open(&segment_dir).expect("open segment");

    // brief_title doc 0: "Breast Cancer Trial" -> breast@0, cancer@1.
    assert!(reader.term("0:breast").expect("term").has_positions);
    assert_eq!(
        reader.postings_with_positions("0:breast").expect("read"),
        vec![(0, vec![0]), (2, vec![0])]
    );
    assert_eq!(
        reader.postings_with_positions("0:cancer").expect("read"),
        vec![(0, vec![1]), (2, vec![1])]
    );
    // eligibility_text doc 0: "... adults with breast cancer." -> breast@3, cancer@4.
    assert_eq!(
        reader
            .postings_with_positions("6:breast")
            .expect("read eligibility"),
        vec![(0, vec![3])]
    );
    assert_eq!(
        reader
            .postings_with_positions("6:cancer")
            .expect("read eligibility"),
        vec![(0, vec![4])]
    );

    // A field outside the D7 selection keeps frequencies only.
    assert!(!reader.term("4:obesity").expect("term").has_positions);
    assert_eq!(
        reader.postings_with_positions("4:obesity").expect("read"),
        vec![(0, Vec::new()), (1, Vec::new())]
    );
    assert!(
        SegmentManifest::load(&segment_dir)
            .expect("manifest")
            .positions
    );
}

#[test]
fn builder_can_disable_positions() {
    let dir = test_dir("positions-off");
    let mut builder = IndexBuilder::create(&dir, IndexConfig::without_positions(1_000_000))
        .expect("create builder");
    for (doc_id, doc) in sample_docs().iter().enumerate() {
        builder
            .add_document(u32::try_from(doc_id).expect("doc id fits u32"), doc)
            .expect("add document");
    }
    builder.finish().expect("finish");

    let segment_dir = dir.join(SEGMENTS_DIR).join("seg-000000");
    let reader = SegmentReader::open(&segment_dir).expect("open segment");
    assert!(!reader.term("0:breast").expect("term").has_positions);
    assert_eq!(
        reader.postings_with_positions("0:breast").expect("read"),
        vec![(0, Vec::new()), (2, Vec::new())]
    );
    assert!(
        !SegmentManifest::load(&segment_dir)
            .expect("manifest")
            .positions
    );
}

#[test]
fn small_memory_budget_flushes_multiple_segments() {
    let docs = generated_docs(12);
    let multi_dir = test_dir("multi");
    let single_dir = test_dir("single");
    let multi = build(&multi_dir, &docs, 100);
    let single = build(&single_dir, &docs, 1_000_000);

    assert!(multi.segments.len() > 1, "expected several segments");
    assert_eq!(single.segments.len(), 1);
    assert_eq!(multi.stats.postings, single.stats.postings);
    assert_eq!(all_postings(&multi_dir), all_postings(&single_dir));
}

#[test]
fn attribute_columns_round_trip() {
    let dir = test_dir("attributes");
    let docs = sample_docs();
    build_attributes(&dir, &docs);

    let attributes = Attributes::open(&dir).expect("open attributes");
    assert_eq!(attributes.doc_count(), 3);

    let row = attributes.row(0).expect("row 0");
    assert_eq!(row.age_min_days, Some(3650));
    assert_eq!(row.age_max_days, None);
    assert_eq!(row.sex, SEX_FEMALE);
    assert_eq!(row.status, STATUS_RECRUITING);
    assert_eq!(row.phase, PHASE_2 | PHASE_3);
    assert_eq!(row.start_date_days, Some(18_336));
    assert_eq!(row.enrollment, Some(120));

    let row = attributes.row(1).expect("row 1");
    assert_eq!(row.age_min_days, None);
    assert_eq!(row.age_max_days, Some(21_915));
    assert_eq!(row.sex, SEX_MALE);
    assert_eq!(row.status, STATUS_COMPLETED);
    assert_eq!(row.phase, PHASE_1);
    assert_eq!(row.start_date_days, days_since_epoch("1999-01-01"));
    assert_eq!(row.enrollment, None);

    let row = attributes.row(2).expect("row 2");
    assert_eq!(row.age_min_days, Some(6570));
    assert_eq!(row.age_max_days, Some(29_220));
    assert_eq!(row.sex, SEX_ALL);
    assert_eq!(row.status, STATUS_UNKNOWN);
    assert_eq!(row.phase, PHASE_NA);
    assert_eq!(row.start_date_days, days_since_epoch("2010-07-01"));
    assert_eq!(row.enrollment, Some(50));

    assert_eq!(attributes.row(3), None);
    assert_eq!(attributes.age_min_days(0), Some(3650));
    assert_eq!(attributes.sex(1), Some(SEX_MALE));
}

#[test]
fn corrupted_attribute_columns_are_rejected() {
    let dir = test_dir("attributes-corrupt");
    build_attributes(&dir, &sample_docs());
    let path = dir.join(ATTRIBUTES_FILE);
    let mut bytes = fs::read(&path).expect("read attributes");
    bytes[16] ^= 0xFF;
    fs::write(&path, bytes).expect("write corrupted attributes");
    assert!(Attributes::open(&dir).is_err());
}

#[test]
fn two_builds_are_byte_identical() {
    let docs = generated_docs(12);
    let first = test_dir("determinism-a");
    let second = test_dir("determinism-b");
    build(&first, &docs, 100);
    build_attributes(&first, &docs);
    build(&second, &docs, 100);
    build_attributes(&second, &docs);
    assert_eq!(dir_snapshot(&first), dir_snapshot(&second));
}

#[test]
fn rejects_non_dense_document_ids() {
    let dir = test_dir("doc-order");
    let mut builder = IndexBuilder::create(&dir, IndexConfig::default()).expect("create");
    let error = builder
        .add_document(1, &sample_docs()[0])
        .expect_err("doc id 1 without doc id 0 must fail");
    assert!(matches!(
        error,
        BuildError::DocIdOrder {
            expected: 0,
            found: 1
        }
    ));
}

#[test]
fn builder_records_block_statistics() {
    let dir = test_dir("block-stats");
    let docs = generated_docs(150);
    build(&dir, &docs, 1_000_000);

    let mut terms = 0;
    for entry in fs::read_dir(dir.join(SEGMENTS_DIR)).expect("read segments") {
        let reader = SegmentReader::open(entry.expect("segment entry").path()).expect("open");
        for term in reader.terms() {
            for block in reader.block_index(&term.term).blocks() {
                // Every block holds at least one posting of a non-empty field,
                // so both statistics are known and positive.
                assert!(block.max_tf > 0, "term {} lost its max tf", term.term);
                assert!(block.min_doc_len > 0, "term {} lost its length", term.term);
            }
            terms += 1;
        }
    }
    assert!(terms > 0, "the build wrote no terms");
}
