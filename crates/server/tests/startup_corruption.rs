//! Server-side corruption campaign: a flipped byte in `segment.bpvs` must be
//! refused at startup with a clear checksum error, never a panic.
//!
//! The segment-level corruption sweeps live in
//! `crates/indexer/tests/segment_format.rs`; this test covers what the server
//! does with a corrupted index: `AppState::load` returns an error, and the
//! binary exits non-zero with that error on stderr instead of panicking.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use browspriv_indexer::attributes::AttributesBuilder;
use browspriv_indexer::builder::{IndexBuilder, IndexConfig};
use browspriv_indexer::{SEGMENT_FILE, SegmentError};
use browspriv_server::ranking::RankingConfig;
use browspriv_server::state::{AppState, INDEX_MANIFEST_FILE, StateError};
use serde_json::json;
use tempfile::TempDir;

/// How long the binary may take to report the corrupted index.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

/// Builds a one-document index with attributes, document store, rules file and
/// manifest in a temporary directory.
fn fixture() -> TempDir {
    let dir = tempfile::tempdir().expect("temporary directory");
    let index_dir = dir.path().join("index");
    let store_dir = dir.path().join("store");
    let rules_dir = dir.path().join("rules");
    fs::create_dir_all(&store_dir).expect("store directory");
    fs::create_dir_all(&rules_dir).expect("rules directory");

    let doc = json!({
        "nct_id": "NCT00000001",
        "brief_title": "Breast cancer chemotherapy trial",
        "summary": "A study of chemotherapy in breast cancer.",
        "conditions": ["Breast Cancer"],
        "snapshot_date": "2026-12-06",
    });

    let mut encoder = zstd::stream::write::Encoder::new(
        File::create(store_dir.join("docs.jsonl.zst")).expect("document store"),
        3,
    )
    .expect("zstd encoder");
    writeln!(encoder, "{doc}").expect("document line");
    encoder.finish().expect("zstd finish");

    let rule = json!({"trial_nct": "NCT00000001", "criteria": []});
    let mut encoder = zstd::stream::write::Encoder::new(
        File::create(rules_dir.join("rules.jsonl.zst")).expect("rules file"),
        3,
    )
    .expect("zstd encoder");
    writeln!(encoder, "{rule}").expect("rule line");
    encoder.finish().expect("zstd finish");

    let mut builder =
        IndexBuilder::create(&index_dir, IndexConfig::new(1_000_000)).expect("index builder");
    builder.add_document(0, &doc).expect("document added");
    let summary = builder.finish().expect("index finished");

    let mut attributes = AttributesBuilder::new();
    attributes.push(&doc);
    attributes.finish(&index_dir).expect("attributes");

    fs::write(
        index_dir.join(INDEX_MANIFEST_FILE),
        format!(
            "format=browspriv-index-manifest\nindex_version=test\ndoc_count=1\nsegment_count={}\nterm_count={}\n",
            summary.segments.len(),
            summary.stats.terms
        ),
    )
    .expect("manifest");
    dir
}

/// The data file of the first segment under `index_dir`.
fn segment_path(index_dir: &Path) -> PathBuf {
    let mut segment_dirs: Vec<PathBuf> = fs::read_dir(index_dir.join("segments"))
        .expect("segments directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    segment_dirs.sort();
    segment_dirs
        .first()
        .expect("at least one segment")
        .join(SEGMENT_FILE)
}

/// Flips one byte in the middle of the segment data file.
fn corrupt_segment(index_dir: &Path) {
    let path = segment_path(index_dir);
    let mut bytes = fs::read(&path).expect("read segment");
    let position = bytes.len() / 2;
    bytes[position] ^= 0x01;
    fs::write(&path, &bytes).expect("write corrupted segment");
}

#[test]
fn load_refuses_a_corrupted_segment_with_a_checksum_error() {
    let dir = fixture();
    let index_dir = dir.path().join("index");
    corrupt_segment(&index_dir);

    let error = AppState::load_with_ranking(
        &index_dir,
        dir.path().join("store"),
        dir.path().join("rules"),
        RankingConfig::default(),
    )
    .expect_err("a corrupted segment must be refused");

    match &error {
        StateError::Segment(SegmentError::ChecksumMismatch { .. }) => {}
        other => panic!("expected a checksum mismatch, got {other:?}"),
    }
    let message = error.to_string();
    println!("corruption refusal: {message}");
    assert!(message.starts_with("segment error:"), "{message}");
    assert!(message.contains("segment checksum mismatch"), "{message}");
}

#[test]
fn binary_refuses_a_missing_index_directory() {
    let dir = fixture();
    let stderr_path = dir.path().join("missing-stderr.txt");
    let stderr = File::create(&stderr_path).expect("stderr file");
    let status = Command::new(env!("CARGO_BIN_EXE_browspriv-server"))
        .arg("--index")
        .arg(dir.path().join("absent"))
        .arg("--store")
        .arg(dir.path().join("store"))
        .arg("--rules")
        .arg(dir.path().join("rules"))
        .arg("--addr")
        .arg("127.0.0.1:0")
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr))
        .status()
        .expect("run browspriv-server");

    assert!(!status.success(), "server started without an index");
    let stderr = fs::read_to_string(&stderr_path).expect("server stderr");
    assert!(stderr.contains("cannot load server state"), "{stderr}");
    assert!(!stderr.to_lowercase().contains("panicked"), "{stderr}");
}

#[test]
fn binary_exits_with_the_error_instead_of_panicking() {
    let dir = fixture();
    let index_dir = dir.path().join("index");
    corrupt_segment(&index_dir);

    let stderr_path = dir.path().join("server-stderr.txt");
    let stderr = File::create(&stderr_path).expect("stderr file");
    let mut child = Command::new(env!("CARGO_BIN_EXE_browspriv-server"))
        .arg("--index")
        .arg(&index_dir)
        .arg("--store")
        .arg(dir.path().join("store"))
        .arg("--rules")
        .arg(dir.path().join("rules"))
        .arg("--addr")
        .arg("127.0.0.1:0")
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr))
        .spawn()
        .expect("spawn browspriv-server");

    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for browspriv-server") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("browspriv-server did not exit on a corrupted index");
        }
        std::thread::sleep(Duration::from_millis(25));
    };

    let stderr = fs::read_to_string(&stderr_path).expect("server stderr");
    assert!(
        !status.success(),
        "server accepted a corrupted index: {stderr}"
    );
    assert!(
        stderr.contains("segment checksum mismatch"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !stderr.to_lowercase().contains("panicked"),
        "server panicked: {stderr}"
    );
}
