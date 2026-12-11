//! Segment-vs-in-memory differential: one scoring path, two posting sources.
//!
//! The served retriever ([`browspriv_engine::bm25f_retriever::retrieve`]) runs
//! over a [`SegmentIndex`], the offline evaluator scores an
//! [`InMemoryIndex`], and both must return the same top-k with the same
//! scores. The corpus is built once into an on-disk index (several segments,
//! because the posting budget is small) and once into the reference index.
//!
//! Three properties are checked:
//!
//! 1. A segment cursor yields exactly the `(doc, tf)` stream the dictionary
//!    stores.
//! 2. Every cursor's upper and block bounds dominate the contributions they
//!    claim to cover. This is the invariant the pruning algorithms rely on;
//!    a violated bound silently changes the ranking.
//! 3. `retrieve` over segments matches `Bm25f` over the in-memory index on
//!    random queries, including repeated terms, and the exact union document
//!    frequency is not the sum of the per-field frequencies.

use std::path::Path;

use browspriv_engine::bm25::Bm25Params;
use browspriv_engine::bm25f::Bm25f;
use browspriv_engine::bm25f_retriever::{
    QueryPlan, RetrieverConfig, TermQuery, retrieve, retrieve_parallel,
};
use browspriv_engine::index::InMemoryIndex;
use browspriv_engine::postings::POSTINGS_PER_BLOCK;
use browspriv_engine::segment_index::{FIELD_COUNT, SegmentIndex};
use browspriv_engine::segment_reader::SegmentReader;
use browspriv_engine::source::{DfCache, PostingsSource, TermCursor};
use browspriv_indexer::builder::{IndexBuilder, IndexConfig};
use browspriv_indexer::fields::{Field, for_each_token};
use serde_json::{Value, json};

/// Per-field weights used by the differential (title and summary weighted).
const WEIGHTS: [f32; FIELD_COUNT] = [2.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// A deterministic corpus: 80 documents over a small vocabulary, with fields
/// of very different lengths so length normalization is exercised.
fn corpus() -> Vec<Value> {
    let words = [
        "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
    ];
    (0..80_u32)
        .map(|doc| {
            let pick = |offset: u32, length: usize| -> String {
                (0..length)
                    .map(|step| {
                        let step = u32::try_from(step).unwrap_or(0);
                        let index = usize::try_from((doc + offset + step * 3) % 10).unwrap_or(0);
                        words[index]
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            json!({
                "nct_id": format!("NCT{doc:08}"),
                "brief_title": pick(0, 2 + usize::try_from(doc % 3).unwrap()),
                "summary": pick(1, 4 + usize::try_from(doc % 5).unwrap()),
                "conditions": [words[usize::try_from(doc % 10).unwrap()]],
                "eligibility_text": if doc % 4 == 0 { pick(2, 6) } else { String::new() },
                "status": "RECRUITING",
            })
        })
        .collect()
}

/// Per-document field lengths, as the builder computes them.
fn field_lengths(docs: &[Value]) -> Vec<[u32; FIELD_COUNT]> {
    docs.iter()
        .map(|doc| {
            std::array::from_fn(|field| {
                let Some(text) = Field::from_id(u8::try_from(field).unwrap_or(0))
                    .and_then(|field| field.extract(doc))
                else {
                    return 0;
                };
                let mut length = 0_u32;
                for_each_token(&text, |_| length += 1);
                length
            })
        })
        .collect()
}

/// Average field length over the documents carrying the field.
fn field_avgdl(lengths: &[[u32; FIELD_COUNT]]) -> [f32; FIELD_COUNT] {
    std::array::from_fn(|field| {
        let carrying = lengths.iter().filter(|row| row[field] > 0).count();
        if carrying == 0 {
            return 0.0;
        }
        let total: u64 = lengths.iter().map(|row| u64::from(row[field])).sum();
        #[allow(clippy::cast_precision_loss)] // Token totals stay far below 2^24.
        let average = total as f32 / carrying as f32;
        average
    })
}

/// Builds several on-disk segments for `docs`.
fn build_segments(root: &Path, docs: &[Value]) -> Vec<SegmentReader> {
    let mut builder = IndexBuilder::create(root, IndexConfig::new(200)).expect("index builder");
    for (doc_id, doc) in docs.iter().enumerate() {
        builder
            .add_document(u32::try_from(doc_id).expect("document id"), doc)
            .expect("document added");
    }
    let summary = builder.finish().expect("index finished");
    summary
        .segments
        .iter()
        .enumerate()
        .map(|(index, _)| {
            SegmentReader::open(root.join("segments").join(format!("seg-{index:06}")))
                .expect("segment opens")
        })
        .collect()
}

/// Builds the in-memory reference index from the same field texts.
fn memory_index(docs: &[Value]) -> InMemoryIndex {
    let mut index = InMemoryIndex::new();
    for (doc_id, doc) in docs.iter().enumerate() {
        let texts: Vec<(u8, String)> = Field::ALL
            .iter()
            .filter_map(|field| field.extract(doc).map(|text| (field.id(), text)))
            .collect();
        let fields: Vec<(u8, &str)> = texts
            .iter()
            .map(|(field, text)| (*field, text.as_str()))
            .collect();
        index.add_document_fields(u32::try_from(doc_id).expect("document id"), &fields);
    }
    index
}

/// Deterministic linear congruential generator (Numerical Recipes constants).
struct Lcg(u64);

impl Lcg {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from(self.0 >> 32).unwrap_or(0)
    }

    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            usize::try_from(self.next_u32()).unwrap_or(0) % bound
        }
    }
}

const VOCABULARY: [&str; 10] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
];

fn plan_for(terms: &[String]) -> QueryPlan {
    QueryPlan {
        terms: terms
            .iter()
            .map(|term| TermQuery {
                term: term.clone(),
                fields: (0..u8::try_from(FIELD_COUNT).unwrap_or(0)).collect(),
                weight: 1.0,
                required: false,
                negated: false,
            })
            .collect(),
        phrases: Vec::new(),
    }
}

fn retriever_config(k: usize) -> RetrieverConfig<'static> {
    RetrieverConfig {
        k,
        params: Bm25Params::default(),
        weights: &WEIGHTS,
        field_priority: &[],
        accept: None,
        block_max: true,
        threshold: f32::NEG_INFINITY,
    }
}

#[test]
fn the_segment_differential_matches_the_in_memory_reference() {
    let docs = corpus();
    let directory = tempfile::tempdir().expect("temporary directory");
    let segments = build_segments(directory.path(), &docs);
    assert!(segments.len() > 1, "the fixture must span several segments");
    let lengths = field_lengths(&docs);
    let avgdl = field_avgdl(&lengths);
    let cache = DfCache::default();
    let source = SegmentIndex::new(&segments, &lengths, &avgdl, &cache).expect("segment index");
    let memory = memory_index(&docs);
    let reference = Bm25f::new(&memory, Bm25Params::default(), WEIGHTS.to_vec());

    let mut rng = Lcg::new(0x5EED_0B25);
    let mut mismatches = Vec::new();
    for case in 0..2_000 {
        let term_count = 1 + rng.below(5);
        let mut terms: Vec<String> = Vec::with_capacity(term_count);
        for _ in 0..term_count {
            let term = VOCABULARY[rng.below(VOCABULARY.len())].to_owned();
            if !terms.contains(&term) {
                terms.push(term);
            }
        }
        if terms.is_empty() {
            continue;
        }
        let k = [1, 5, 10, 50][rng.below(4)];
        let expected: Vec<(u32, f32)> = reference
            .search(&terms, k)
            .into_iter()
            .map(|hit| (hit.doc_id, hit.score))
            .collect();
        // First prove the cursor scores identically without any pruning: the
        // same `Bm25f` code over the segment source.
        let exhaustive_segments = Bm25f::new(&source, Bm25Params::default(), WEIGHTS.to_vec());
        let segment_scores: Vec<(u32, f32)> = exhaustive_segments
            .search(&terms, k)
            .into_iter()
            .map(|hit| (hit.doc_id, hit.score))
            .collect();
        if segment_scores.len() != expected.len()
            || segment_scores
                .iter()
                .zip(&expected)
                .any(|(a, b)| a.0 != b.0 || (a.1 - b.1).abs() >= 1e-5)
        {
            mismatches.push(format!(
                "exhaustive case {case}: query {terms:?} k {k}: segments {segment_scores:?} memory {expected:?}"
            ));
            if mismatches.len() >= 5 {
                break;
            }
            continue;
        }
        let (hits, _) =
            retrieve(&source, &plan_for(&terms), &retriever_config(k)).expect("segment retrieval");
        let actual: Vec<(u32, f32)> = hits.iter().map(|hit| (hit.doc_id, hit.score)).collect();
        let same_ids =
            actual.len() == expected.len() && actual.iter().zip(&expected).all(|(a, b)| a.0 == b.0);
        let close = actual
            .iter()
            .zip(&expected)
            .all(|(a, b)| (a.1 - b.1).abs() < 1e-5);
        if !same_ids || !close {
            mismatches.push(format!(
                "case {case}: query {terms:?} k {k}: actual {actual:?} expected {expected:?}"
            ));
            if mismatches.len() >= 5 {
                break;
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn cursor_streams_match_the_stored_postings() {
    let docs = corpus();
    let directory = tempfile::tempdir().expect("temporary directory");
    let segments = build_segments(directory.path(), &docs);
    let lengths = field_lengths(&docs);
    let avgdl = field_avgdl(&lengths);
    let cache = DfCache::default();
    let source = SegmentIndex::new(&segments, &lengths, &avgdl, &cache).expect("segment index");
    let weights = [1.0_f32; FIELD_COUNT];

    let mut checked = 0;
    for field in Field::ALL {
        for term in VOCABULARY {
            let key = field.term_key(term);
            let mut expected: Vec<(u32, u32)> = Vec::new();
            for segment in &segments {
                expected.extend(segment.postings(&key).expect("postings"));
            }
            let Some(mut cursor) = source.bm25f_cursor(
                term,
                &[field.id()],
                1.0,
                1.0,
                Bm25Params::default(),
                &weights,
            ) else {
                assert!(
                    expected.is_empty(),
                    "{}: stored postings, no cursor",
                    field.term_key(term)
                );
                continue;
            };
            let mut actual = Vec::new();
            while let Some(doc_id) = cursor.doc_id() {
                let mut entries = Vec::new();
                cursor.explain(0, &mut entries);
                let tf = entries.first().map_or(0, |entry| entry.tf);
                actual.push((doc_id, tf));
                cursor.advance();
            }
            assert_eq!(actual, expected, "{}", field.term_key(term));
            checked += 1;
        }
    }
    assert!(checked > 0);
}

#[test]
fn bounds_dominate_every_posting_and_block() {
    let docs = corpus();
    let directory = tempfile::tempdir().expect("temporary directory");
    let segments = build_segments(directory.path(), &docs);
    let lengths = field_lengths(&docs);
    let avgdl = field_avgdl(&lengths);
    let cache = DfCache::default();
    let source = SegmentIndex::new(&segments, &lengths, &avgdl, &cache).expect("segment index");
    let weights = [1.0_f32; FIELD_COUNT];
    let params = Bm25Params::default();
    let mut checked = 0_usize;

    for field in Field::ALL {
        for term in VOCABULARY {
            let idf = 1.0_f32;
            let Some(mut cursor) =
                source.bm25f_cursor(term, &[field.id()], 1.0, idf, params, &weights)
            else {
                continue;
            };
            // Walk document by document; every contribution in a block must
            // be below the block bound reported at the block's first doc.
            let mut block_bound = f32::NEG_INFINITY;
            let mut block_end: Option<u32> = None;
            while let Some(doc_id) = cursor.doc_id() {
                if block_end.is_none_or(|end| doc_id > end) {
                    block_bound = cursor.block_bound();
                    block_end = Some(cursor.block_end());
                }
                let (score, _) = cursor.contribution();
                assert!(
                    score <= cursor.upper_bound() + 1e-6,
                    "{}: upper bound {} below contribution {score} at {doc_id}",
                    field.term_key(term),
                    cursor.upper_bound()
                );
                assert!(
                    score <= block_bound + 1e-6,
                    "{}: block bound {block_bound} below contribution {score} at {doc_id} (block end {block_end:?})",
                    field.term_key(term)
                );
                checked += 1;
                cursor.advance();
            }
        }
    }
    assert!(checked > POSTINGS_PER_BLOCK, "enough postings checked");
}

#[test]
fn parallel_segment_retrieval_matches_the_single_pass() {
    let docs = corpus();
    let directory = tempfile::tempdir().expect("temporary directory");
    let segments = build_segments(directory.path(), &docs);
    assert!(segments.len() > 1, "the fixture must span several segments");
    let lengths = field_lengths(&docs);
    let avgdl = field_avgdl(&lengths);
    let cache = DfCache::default();
    let source = SegmentIndex::new(&segments, &lengths, &avgdl, &cache).expect("segment index");
    let mut rng = Lcg::new(0x5EED_9A11);
    for case in 0..300 {
        let term_count = 1 + rng.below(5);
        let mut terms: Vec<String> = Vec::with_capacity(term_count);
        for _ in 0..term_count {
            let term = VOCABULARY[rng.below(VOCABULARY.len())].to_owned();
            if !terms.contains(&term) {
                terms.push(term);
            }
        }
        if terms.is_empty() {
            continue;
        }
        let k = [1, 5, 10, 50][rng.below(4)];
        let plan = plan_for(&terms);
        // The accept closure is shared by every segment worker; vary its
        // divisor so the filter path is exercised, not just carried.
        let filter = |doc: u32| !doc.is_multiple_of(filter_divisor(case));
        let config = RetrieverConfig {
            k,
            params: Bm25Params::default(),
            weights: &WEIGHTS,
            field_priority: &[],
            accept: Some(&filter),
            block_max: true,
            threshold: f32::NEG_INFINITY,
        };
        let (sequential, _) = retrieve(&source, &plan, &config).expect("sequential retrieval");
        for workers in [2_usize, 3, 8] {
            // Both the plain per-segment merge and the shared-threshold path
            // must return exactly the single-pass ranking.
            for seed_from_segments in [false, true] {
                let (parallel, _) =
                    retrieve_parallel(&source, &plan, &config, workers, seed_from_segments)
                        .expect("parallel retrieval");
                assert_eq!(
                    parallel.len(),
                    sequential.len(),
                    "case {case}, workers {workers}, seed {seed_from_segments}"
                );
                for (left, right) in parallel.iter().zip(&sequential) {
                    assert_eq!(
                        left.doc_id, right.doc_id,
                        "case {case}, workers {workers}, seed {seed_from_segments}"
                    );
                    assert_eq!(
                        left.score.to_bits(),
                        right.score.to_bits(),
                        "case {case}, workers {workers}, seed {seed_from_segments}: score must be bit-identical"
                    );
                    assert_eq!(left.matched_field, right.matched_field);
                    assert_eq!(left.contributions, right.contributions);
                }
            }
        }
    }
}

/// A stable per-case filter divisor, so the test is deterministic.
fn filter_divisor(case: usize) -> u32 {
    u32::try_from(case % 5).unwrap_or(0) + 2
}

#[test]
fn document_frequency_is_the_exact_union_not_the_field_sum() {
    let docs: Vec<Value> = (0..40_u32)
        .map(|doc| {
            // The term appears in both the title and the summary of even
            // documents: the union is 40, the per-field sum is 60.
            let title = if doc % 2 == 0 { "overlap" } else { "filler" };
            json!({
                "nct_id": format!("NCT{doc:08}"),
                "brief_title": title,
                "summary": if doc % 2 == 0 { "overlap summary" } else { "other text" },
            })
        })
        .collect();
    let directory = tempfile::tempdir().expect("temporary directory");
    let segments = build_segments(directory.path(), &docs);
    let lengths = field_lengths(&docs);
    let avgdl = field_avgdl(&lengths);
    let cache = DfCache::default();
    let source = SegmentIndex::new(&segments, &lengths, &avgdl, &cache).expect("segment index");
    let over = source.document_frequency("overlap");
    assert_eq!(over, 20, "union over fields counts each document once");
    let field_sum: u32 = segments
        .iter()
        .map(|segment| segment.doc_freq("0:overlap") + segment.doc_freq("2:overlap"))
        .sum();
    assert_eq!(field_sum, 40, "the per-field frequencies overcount");
    assert_ne!(over, field_sum);
    // And the cached value is what the in-memory reference reports.
    let memory = memory_index(&docs);
    assert_eq!(over, PostingsSource::document_frequency(&memory, "overlap"));
    assert_eq!(source.df_statistics().misses, 1);
    let _ = source.document_frequency("overlap");
    assert_eq!(source.df_statistics().hits, 1);
}
