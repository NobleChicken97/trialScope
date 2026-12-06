//! End-to-end tests for the segment format: round-trip, positions, corruption,
//! version handling, determinism and a seeded fuzz loop.

use std::fs;
use std::path::{Path, PathBuf};

use browspriv_indexer::{
    FLAG_POSITIONS, FOOTER_SIZE, FORMAT_VERSION, MANIFEST_FILE, SEGMENT_FILE, SegmentError,
    SegmentManifest, SegmentMeta, SegmentReader, SegmentSummary, SegmentWriter, crc32,
    encode_blocks, encode_blocks_with_lengths, encode_blocks_with_positions,
};

/// Deterministic pseudo-random generator (64-bit LCG, MMIX constants).
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from(self.0 >> 32).expect("upper half fits u32")
    }

    /// Uniform value in `0..bound`; `bound` must be non-zero.
    fn next_usize(&mut self, bound: usize) -> usize {
        usize::try_from(self.next_u32()).expect("u32 fits usize") % bound
    }
}

/// Creates (and empties) a per-test directory under the cargo temp dir.
fn test_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("segment-format")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test directory");
    dir
}

/// Writes a small deterministic segment and returns its summary.
fn write_sample_segment(dir: &Path) -> SegmentSummary {
    let mut writer =
        SegmentWriter::create(dir, SegmentMeta::new(100)).expect("create sample writer");
    for index in 0..10u32 {
        let term = format!("term-{index:02}");
        let postings: Vec<(u32, u32)> = (0..=index).map(|doc| (doc * 3, doc + 1)).collect();
        writer.add_term(&term, &postings);
    }
    writer.finish().expect("finish sample segment")
}

#[test]
fn round_trips_ten_thousand_postings_over_five_hundred_terms() {
    let dir = test_dir("roundtrip");
    let doc_count = 20_000u32;
    let mut rng = Lcg::new(0xC0FF_EE00_1234_5678);
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(doc_count)).expect("create");
    let mut expected = Vec::new();
    let mut total_postings = 0usize;

    for index in 0..500usize {
        let term = format!("term-{index:04}");
        let mut doc = rng.next_u32() % 8;
        let mut postings = Vec::new();
        for _ in 0..20 {
            postings.push((doc, 1 + rng.next_u32() % 5));
            doc += 1 + rng.next_u32() % 40;
        }
        total_postings += postings.len();
        writer.add_term(&term, &postings);
        expected.push((term, postings));
    }
    assert_eq!(total_postings, 10_000);

    let summary = writer.finish().expect("finish");
    assert_eq!(summary.term_count, 500);
    assert_eq!(summary.doc_count, doc_count);

    let reader = SegmentReader::open(&dir).expect("open");
    assert_eq!(reader.doc_count(), doc_count);
    assert_eq!(reader.term_count(), 500);
    let terms: Vec<&str> = reader.iter_terms().collect();
    let expected_terms: Vec<&str> = expected.iter().map(|(term, _)| term.as_str()).collect();
    assert_eq!(terms, expected_terms);

    for (term, postings) in &expected {
        assert_eq!(
            reader.doc_freq(term),
            u32::try_from(postings.len()).unwrap()
        );
        assert_eq!(&reader.postings(term).expect("postings"), postings);
        let block_index = reader.block_index(term);
        let (_, expected_index) = encode_blocks(postings);
        assert_eq!(block_index.blocks(), expected_index.blocks());
    }
}

#[test]
fn block_meta_groups_large_posting_lists() {
    let dir = test_dir("blocks");
    let postings: Vec<(u32, u32)> = (0..300u32).map(|index| (index * 2, 1)).collect();
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(1_000)).expect("create");
    writer.add_term("big", &postings);
    writer.add_term("small", &[(7, 3)]);
    writer.finish().expect("finish");

    let reader = SegmentReader::open(&dir).expect("open");
    let index = reader.block_index("big");
    assert_eq!(index.len(), 3);
    assert_eq!(index.blocks()[0].first_doc_id, postings[0].0);
    assert_eq!(index.blocks()[1].first_doc_id, postings[128].0);
    assert_eq!(index.blocks()[2].first_doc_id, postings[256].0);
    assert_eq!(index.block_for_doc(postings[200].0), Some(1));
    assert_eq!(reader.block_index("small").len(), 1);
    assert!(reader.block_index("absent").is_empty());
}

#[test]
fn block_statistics_round_trip_through_the_segment() {
    let dir = test_dir("block-stats");
    let postings: Vec<(u32, u32)> = (0..300u32)
        .map(|index| (index * 2, index % 5 + 1))
        .collect();
    let lengths: Vec<u32> = (0..600u32).map(|doc| 80 - doc % 30).collect();
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(1_000)).expect("create");
    writer.add_term_with_lengths("big", &postings, &lengths);
    writer.finish().expect("finish");

    let reader = SegmentReader::open(&dir).expect("open");
    let (_, expected) = encode_blocks_with_lengths(&postings, &lengths);
    assert_eq!(reader.block_index("big").blocks(), expected.blocks());
    // The statistics are real: three blocks with known tf/length extremes.
    let blocks = reader.block_index("big");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks.blocks()[0].max_tf, 5);
    assert_eq!(
        blocks.blocks()[0].min_doc_len,
        (0..128u32)
            .map(|i| 80 - (i * 2) % 30)
            .min()
            .expect("a block")
    );
}

#[test]
fn empty_segment_roundtrips() {
    let dir = test_dir("empty");
    let writer = SegmentWriter::create(&dir, SegmentMeta::new(0)).expect("create");
    let summary = writer.finish().expect("finish");
    assert_eq!(summary.term_count, 0);
    assert_eq!(summary.block_count, 0);

    let reader = SegmentReader::open(&dir).expect("open");
    assert_eq!(reader.doc_count(), 0);
    assert_eq!(reader.term_count(), 0);
    assert!(reader.iter_terms().next().is_none());
    assert!(reader.term("missing").is_none());
    assert_eq!(reader.doc_freq("missing"), 0);
    assert_eq!(reader.postings("missing").expect("postings"), Vec::new());
    assert!(reader.block_index("missing").is_empty());
    assert_eq!(reader.terms(), []);
}

#[test]
fn term_lookup_handles_edge_cases() {
    let dir = test_dir("lookup");
    let mut terms = vec!["", "a", "aa", "ab", "b", "ba", "zzz", "\u{e9}"];
    terms.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));

    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(10)).expect("create");
    for (index, term) in terms.iter().enumerate() {
        writer.add_term(term, &[(u32::try_from(index).unwrap(), 1)]);
    }
    writer.finish().expect("finish");

    let reader = SegmentReader::open(&dir).expect("open");
    for term in &terms {
        assert!(reader.term(term).is_some(), "present term {term:?}");
        assert_eq!(reader.doc_freq(term), 1, "term {term:?}");
    }
    for absent in ["aaa", "c", "z", "\u{e9}a", "0", "zzzz"] {
        assert!(reader.term(absent).is_none(), "absent term {absent:?}");
        assert_eq!(reader.doc_freq(absent), 0, "absent term {absent:?}");
        assert!(
            reader.postings(absent).expect("postings").is_empty(),
            "absent term {absent:?}"
        );
        assert!(
            reader.block_index(absent).is_empty(),
            "absent term {absent:?}"
        );
    }
    assert_eq!(reader.iter_terms().count(), terms.len());
}

#[test]
#[should_panic(expected = "strictly increasing")]
fn out_of_order_terms_panic() {
    let dir = test_dir("order");
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(5)).expect("create");
    writer.add_term("b", &[(0, 1)]);
    writer.add_term("a", &[(0, 1)]);
}

#[test]
#[should_panic(expected = "doc_count")]
fn posting_beyond_doc_count_panics() {
    let dir = test_dir("doc-bound");
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(5)).expect("create");
    writer.add_term("a", &[(5, 1)]);
}

#[test]
fn content_corruption_reports_a_checksum_mismatch() {
    let dir = test_dir("checksum");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let mut bytes = fs::read(&path).expect("read segment");
    let position = bytes.len() / 2;
    bytes[position] ^= 0x01;
    fs::write(&path, &bytes).expect("write corrupted segment");

    match SegmentReader::open(&dir) {
        Err(SegmentError::ChecksumMismatch { .. }) => {}
        other => panic!("expected a checksum mismatch, got {other:?}"),
    }
}

#[test]
fn corrupted_term_count_is_a_clean_error() {
    // The footer, term count included, is outside the data checksum. A
    // flipped count must be caught by the dictionary bounds check instead of
    // aborting on a huge allocation.
    let dir = test_dir("term-count");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let mut bytes = fs::read(&path).expect("read segment");
    let footer = bytes.len() - FOOTER_SIZE;
    // Footer magic (4 bytes) + six u64 fields precede the term count.
    let count_at = footer + 4 + 6 * 8;
    bytes[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(&path, &bytes).expect("write corrupted term count");

    match SegmentReader::open(&dir) {
        Err(SegmentError::Corrupt(message)) => {
            assert!(message.contains("term count"), "{message}");
        }
        other => panic!("expected a corrupt term-count error, got {other:?}"),
    }
}

#[test]
fn every_single_byte_corruption_is_rejected() {
    let dir = test_dir("corruption-sweep");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let original = fs::read(&path).expect("read segment");
    assert!(original.len() > 100);

    for position in 0..original.len() {
        let mut corrupted = original.clone();
        corrupted[position] ^= 0x01;
        fs::write(&path, &corrupted).expect("write corrupted segment");
        assert!(
            SegmentReader::open(&dir).is_err(),
            "corruption at byte {position} was not rejected"
        );
    }
    fs::write(&path, &original).expect("restore segment");
}

#[test]
fn every_truncation_is_rejected() {
    let dir = test_dir("truncation");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let original = fs::read(&path).expect("read segment");

    for cut in 0..original.len() {
        fs::write(&path, &original[..cut]).expect("write truncated segment");
        assert!(
            SegmentReader::open(&dir).is_err(),
            "truncation at {cut} was not rejected"
        );
    }
    fs::write(&path, &original).expect("restore segment");
}

#[test]
fn unsupported_format_versions_are_refused() {
    let dir = test_dir("version");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let original = fs::read(&path).expect("read segment");

    // v1 predates the current layout and is refused.
    let mut bytes = original.clone();
    bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
    fs::write(&path, &bytes).expect("write version 1 header");
    assert!(matches!(
        SegmentReader::open(&dir),
        Err(SegmentError::UnsupportedVersion {
            found: 1,
            supported: FORMAT_VERSION
        })
    ));

    // So is a future version.
    let mut bytes = original.clone();
    bytes[4..8].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    fs::write(&path, &bytes).expect("write future version header");
    assert!(matches!(
        SegmentReader::open(&dir),
        Err(SegmentError::UnsupportedVersion { found, supported: FORMAT_VERSION })
            if found == FORMAT_VERSION + 1
    ));

    // The writer only writes the current version.
    let writer_dir = test_dir("version-writer");
    for refused in [1u32, 2] {
        assert!(matches!(
            SegmentWriter::create(
                &writer_dir,
                SegmentMeta {
                    doc_count: 1,
                    format_version: refused,
                }
            ),
            Err(SegmentError::UnsupportedVersion {
                found,
                supported: FORMAT_VERSION
            }) if found == refused
        ));
    }
}

#[test]
fn version_2_files_still_read_without_block_statistics() {
    let dir = test_dir("version-2-read");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let original = fs::read(&path).expect("read segment");
    fs::write(&path, downgrade_to_v2(&original)).expect("write version 2 segment");

    let reader = SegmentReader::open(&dir).expect("a v2 file still opens");
    assert_eq!(reader.term_count(), 10);
    // The v2 block entries carry no tf/length statistics.
    let index = reader.block_index("term-09");
    assert_eq!(index.len(), 1);
    assert_eq!(index.blocks()[0].max_tf, 0);
    assert_eq!(index.blocks()[0].min_doc_len, 0);
}

/// Rewrites a v3 segment file as a v2 one: block entries lose the two
/// statistics fields, and the footer length and checksum follow.
fn downgrade_to_v2(file: &[u8]) -> Vec<u8> {
    const FOOTER: usize = 60;
    let footer_offset = file.len() - FOOTER;
    let u64_at = |start: usize| {
        u64::from_le_bytes(
            file[start..start + 8]
                .try_into()
                .expect("footer field is 8 bytes"),
        )
    };
    let block_offset = usize::try_from(u64_at(footer_offset + 36)).expect("offset fits usize");
    let block_len = usize::try_from(u64_at(footer_offset + 44)).expect("length fits usize");
    let block_meta = &file[block_offset..block_offset + block_len];
    assert_eq!(block_meta.len() % 20, 0, "v3 entries are 20 bytes");

    let mut v2_block_meta = Vec::with_capacity(block_meta.len() / 20 * 16);
    for entry in block_meta.chunks(20) {
        // first doc id + byte offset survive; the reserved max score is zero.
        v2_block_meta.extend_from_slice(&entry[..12]);
        v2_block_meta.extend_from_slice(&0f32.to_le_bytes());
    }

    let mut v2 = file[..block_offset].to_vec();
    v2[4..8].copy_from_slice(&2u32.to_le_bytes());
    v2.extend_from_slice(&v2_block_meta);

    let mut footer = file[footer_offset..].to_vec();
    footer[44..52].copy_from_slice(
        &u64::try_from(v2_block_meta.len())
            .expect("length fits u64")
            .to_le_bytes(),
    );
    let checksum = crc32(&v2);
    footer[56..60].copy_from_slice(&checksum.to_le_bytes());
    v2.extend_from_slice(&footer);
    v2
}

#[test]
fn positions_round_trip_through_the_segment() {
    let dir = test_dir("positions");
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(10)).expect("create");
    writer.add_term("plain", &[(0, 2), (3, 1)]);
    writer.add_term_with_positions("with-positions", &[(0, vec![0, 4, 9]), (7, vec![2])]);
    writer.finish().expect("finish");

    let reader = SegmentReader::open(&dir).expect("open");
    let plain = reader.term("plain").expect("plain term");
    assert!(!plain.has_positions);
    let positioned = reader.term("with-positions").expect("positioned term");
    assert!(positioned.has_positions);

    assert_eq!(
        reader.postings("with-positions").expect("postings"),
        vec![(0, 3), (7, 1)]
    );
    assert_eq!(
        reader
            .postings_with_positions("with-positions")
            .expect("postings with positions"),
        vec![(0, vec![0, 4, 9]), (7, vec![2])]
    );
    // Terms without positions decode to empty position vectors.
    assert_eq!(
        reader
            .postings_with_positions("plain")
            .expect("plain positions"),
        vec![(0, Vec::new()), (3, Vec::new())]
    );

    let manifest = SegmentManifest::load(&dir).expect("manifest");
    assert_eq!(manifest.format_version, FORMAT_VERSION);
    assert!(manifest.positions);
    assert_eq!(manifest.flags, FLAG_POSITIONS);
}

#[test]
fn segments_without_positions_record_the_flag_as_off() {
    let dir = test_dir("no-positions");
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(5)).expect("create");
    writer.add_term("plain", &[(0, 1)]);
    writer.finish().expect("finish");

    let manifest = SegmentManifest::load(&dir).expect("manifest");
    assert!(!manifest.positions);
    assert_eq!(manifest.flags, 0);
    let reader = SegmentReader::open(&dir).expect("open");
    assert!(!reader.term("plain").expect("term").has_positions);
}

#[test]
#[should_panic(expected = "strictly increase")]
fn out_of_order_positions_panic() {
    let dir = test_dir("position-order");
    let mut writer = SegmentWriter::create(&dir, SegmentMeta::new(5)).expect("create");
    writer.add_term_with_positions("a", &[(0, vec![3, 3])]);
}

#[test]
fn output_is_deterministic() {
    let dir_a = test_dir("deterministic-a");
    let dir_b = test_dir("deterministic-b");
    let summary_a = write_sample_segment(&dir_a);
    let summary_b = write_sample_segment(&dir_b);
    assert_eq!(summary_a, summary_b);

    let file_a = fs::read(dir_a.join(SEGMENT_FILE)).expect("read segment a");
    let file_b = fs::read(dir_b.join(SEGMENT_FILE)).expect("read segment b");
    assert_eq!(file_a, file_b);

    let manifest_a = fs::read(dir_a.join(MANIFEST_FILE)).expect("read manifest a");
    let manifest_b = fs::read(dir_b.join(MANIFEST_FILE)).expect("read manifest b");
    assert_eq!(manifest_a, manifest_b);

    let manifest = SegmentManifest::load(&dir_a).expect("load manifest");
    assert_eq!(manifest.format_version, FORMAT_VERSION);
    assert_eq!(manifest.doc_count, summary_a.doc_count);
    assert_eq!(manifest.term_count, summary_a.term_count);
    assert_eq!(manifest.block_count, summary_a.block_count);
    assert_eq!(manifest.data_size, summary_a.data_size);
    assert_eq!(manifest.data_crc32, summary_a.data_crc32);
    assert_eq!(
        u64::try_from(file_a.len()).unwrap(),
        manifest.data_size,
        "manifest data size matches the file"
    );
}

#[test]
fn deterministic_fuzz_roundtrips_random_segments() {
    let mut rng = Lcg::new(0xDEAD_BEEF_0BAD_F00D);
    for case in 0..100 {
        let dir = test_dir(&format!("fuzz-{case}"));
        let doc_count = 1 + rng.next_u32() % 5_000;
        let mut writer =
            SegmentWriter::create(&dir, SegmentMeta::new(doc_count)).expect("create fuzz writer");

        let term_count = rng.next_usize(20);
        let mut terms: Vec<String> = (0..term_count)
            .map(|index| format!("t{}-{index}", rng.next_u32()))
            .collect();
        terms.sort();
        terms.dedup();

        let mut expected = Vec::new();
        for term in &terms {
            let len = rng.next_usize(200);
            let mut postings = Vec::with_capacity(len);
            let mut doc = rng.next_u32() % doc_count;
            for _ in 0..len {
                postings.push((doc, 1 + rng.next_u32() % 9));
                let gap = 1 + rng.next_u32() % 50;
                match doc.checked_add(gap) {
                    Some(next) if next < doc_count => doc = next,
                    _ => break,
                }
            }
            // Half the terms carry positions, so both posting modes are fuzzed.
            let with_positions = if rng.next_u32().is_multiple_of(2) {
                None
            } else {
                let mut list = Vec::with_capacity(postings.len());
                for &(doc, tf) in &postings {
                    let mut positions = Vec::with_capacity(usize::try_from(tf).unwrap());
                    let mut position = rng.next_u32() % 5;
                    for _ in 0..tf {
                        positions.push(position);
                        position += 1 + rng.next_u32() % 10;
                    }
                    list.push((doc, positions));
                }
                Some(list)
            };
            match &with_positions {
                Some(list) => writer.add_term_with_positions(term, list),
                None => writer.add_term(term, &postings),
            }
            expected.push((term.clone(), postings, with_positions));
        }
        writer.finish().expect("finish fuzz segment");

        let reader = SegmentReader::open(&dir).expect("open fuzz segment");
        assert_eq!(reader.doc_count(), doc_count, "case {case}");
        assert_eq!(reader.term_count(), expected.len(), "case {case}");
        let terms_read: Vec<&str> = reader.iter_terms().collect();
        let terms_expected: Vec<&str> = expected.iter().map(|(term, _, _)| term.as_str()).collect();
        assert_eq!(terms_read, terms_expected, "case {case}: term order");
        for (term, postings, with_positions) in &expected {
            assert_eq!(
                reader.doc_freq(term),
                u32::try_from(postings.len()).unwrap(),
                "case {case} term {term:?}: doc frequency"
            );
            assert_eq!(
                &reader.postings(term).expect("fuzz postings"),
                postings,
                "case {case} term {term:?}"
            );
            let expected_blocks = match with_positions {
                Some(list) => encode_blocks_with_positions(list).1,
                None => encode_blocks(postings).1,
            };
            assert_eq!(
                reader.block_index(term).blocks(),
                expected_blocks.blocks(),
                "case {case} term {term:?}: block index"
            );
            let expected_positions: Vec<(u32, Vec<u32>)> = match with_positions {
                Some(list) => list.clone(),
                None => postings
                    .iter()
                    .map(|&(doc, _tf)| (doc, Vec::new()))
                    .collect(),
            };
            assert_eq!(
                reader
                    .postings_with_positions(term)
                    .expect("fuzz positions"),
                expected_positions,
                "case {case} term {term:?}"
            );
        }

        assert_corruption_is_rejected(&dir, &mut rng, case);
    }
}

/// Asserts that sampled bit flips and truncations of the segment data file in
/// `dir` are all rejected: the footer carries a whole-file checksum, so no
/// corruption may go unnoticed, and none may panic the reader.
fn assert_corruption_is_rejected(dir: &Path, rng: &mut Lcg, case: usize) {
    let path = dir.join(SEGMENT_FILE);
    let original = fs::read(&path).expect("read fuzz segment");
    assert!(!original.is_empty(), "a finished segment is never empty");
    for _ in 0..10 {
        let mut bytes = original.clone();
        let position = rng.next_usize(bytes.len());
        let bit = rng.next_u32() % 8;
        bytes[position] ^= 1 << bit;
        fs::write(&path, &bytes).expect("write corrupted fuzz segment");
        assert!(
            SegmentReader::open(dir).is_err(),
            "case {case}: bit flip at byte {position} bit {bit} was not rejected"
        );
    }
    for cut in [
        0,
        original.len() / 4,
        original.len() / 2,
        original.len() - 1,
    ] {
        fs::write(&path, &original[..cut]).expect("write truncated fuzz segment");
        assert!(
            SegmentReader::open(dir).is_err(),
            "case {case}: truncation at {cut} was not rejected"
        );
    }
    fs::write(&path, &original).expect("restore fuzz segment");
}

#[test]
#[cfg(unix)]
fn reader_survives_deleting_the_source_file() {
    let dir = test_dir("deleted-source");
    write_sample_segment(&dir);
    let reader = SegmentReader::open(&dir).expect("open");
    fs::remove_file(dir.join(SEGMENT_FILE)).expect("delete the mapped segment");

    // The mapping owns its pages, so unlinking the file does not invalidate it.
    assert_eq!(reader.term_count(), 10);
    assert_eq!(reader.doc_freq("term-09"), 10);
    let postings = reader.postings("term-09").expect("postings after unlink");
    assert_eq!(postings.len(), 10);
    assert_eq!(postings[0], (0, 1));
    assert_eq!(postings[9], (27, 10));
    assert_eq!(reader.block_index("term-09").len(), 1);
}

#[test]
fn corruption_in_the_mapped_postings_is_caught_on_open() {
    let dir = test_dir("mapped-corruption");
    write_sample_segment(&dir);
    let path = dir.join(SEGMENT_FILE);
    let mut bytes = fs::read(&path).expect("read segment");
    let footer = bytes.len() - FOOTER_SIZE;
    // Footer magic (4 bytes) + dictionary offset and length precede the
    // postings offset.
    let postings_offset = usize::try_from(u64::from_le_bytes(
        bytes[footer + 20..footer + 28]
            .try_into()
            .expect("postings offset is 8 bytes"),
    ))
    .expect("offset fits usize");
    bytes[postings_offset] ^= 0x80;
    fs::write(&path, &bytes).expect("write corrupted segment");

    match SegmentReader::open(&dir) {
        Err(SegmentError::ChecksumMismatch { .. }) => {}
        other => panic!("expected a checksum mismatch, got {other:?}"),
    }
}

#[test]
fn empty_data_file_is_truncated() {
    let dir = test_dir("empty-data-file");
    fs::write(dir.join(SEGMENT_FILE), b"").expect("write empty segment");
    assert!(matches!(
        SegmentReader::open(&dir),
        Err(SegmentError::Truncated)
    ));
}
