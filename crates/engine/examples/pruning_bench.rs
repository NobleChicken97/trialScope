//! Measures the retrieval strategies on a corpus file.
//!
//! The corpus is one UTF-8 document per line (the line number is the document
//! id). The benchmark builds the in-memory index and, for each query, reports
//! per strategy the number of documents fully scored and the wall-clock
//! p50/p95 over many runs.
//!
//! Usage:
//! `cargo run --release -p browspriv-engine --example pruning_bench -- <corpus.tsv> [runs]`

use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fs::File;
use std::hint::black_box;
use std::io::{BufRead, BufReader};
use std::time::Instant;

use browspriv_engine::{
    BlockMaxWand, Bm25, Bm25Params, InMemoryIndex, MaxScore, ScoredDoc, Wand, tokenize,
};

/// Queries measured on the trial corpus.
const QUERIES: [&str; 4] = ["cancer", "diabetes", "breast cancer", "asthma"];

/// Top-k size used for every query.
const K: usize = 10;

/// Runs measured per (query, strategy) when no count is given.
const DEFAULT_RUNS: usize = 100;

/// Untimed runs before measuring.
const WARMUP: usize = 5;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let corpus = args
        .next()
        .ok_or("usage: pruning_bench <corpus.tsv> [runs]")?;
    let runs: usize = match args.next() {
        Some(value) => value.parse()?,
        None => DEFAULT_RUNS,
    };

    let reader = BufReader::new(File::open(&corpus)?);
    let mut index = InMemoryIndex::new();
    for (doc_id, line) in reader.lines().enumerate() {
        index.add_document(u32::try_from(doc_id)?, &line?);
    }
    println!(
        "corpus: {} documents, {} tokens, average length {:.2}",
        index.doc_count(),
        index.term_count(),
        index.average_document_length()
    );
    println!();
    println!("| query | strategy | docs scored | p50 (us) | p95 (us) |");
    println!("|---|---|---:|---:|---:|");

    let params = Bm25Params::default();
    for query in QUERIES {
        let terms: Vec<String> = tokenize(query)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect();
        let bm25 = Bm25::new(&index, params);
        let expected = bm25.search(&terms, K);
        let matching: BTreeSet<u32> = terms
            .iter()
            .flat_map(|term| bm25.score_term(term))
            .map(|(doc, _)| doc)
            .collect();

        let (docs, p50, p95) = measure(runs, || (bm25.search(&terms, K), matching.len()));
        row(query, "exhaustive", docs, p50, p95);

        let wand = Wand::new(&index, params);
        let (docs, p50, p95) = measure(runs, || {
            let (results, stats) = wand.search_with_stats(&terms, K);
            (results, stats.docs_scored)
        });
        row(query, "WAND", docs, p50, p95);

        let maxscore = MaxScore::new(&index, params);
        let (docs, p50, p95) = measure(runs, || {
            let (results, stats) = maxscore.search_with_stats(&terms, K);
            (results, stats.docs_scored)
        });
        row(query, "MaxScore", docs, p50, p95);

        let bmw = BlockMaxWand::new(&index, params);
        let (docs, p50, p95) = measure(runs, || {
            let (results, stats) = bmw.search_with_stats(&terms, K);
            (results, stats.docs_scored)
        });
        row(query, "BMW", docs, p50, p95);

        // Every strategy must return the exhaustive top-k; the differential
        // tests cover this in depth, the check here keeps the table honest.
        for (strategy, results) in [
            ("WAND", wand.search(&terms, K)),
            ("MaxScore", maxscore.search(&terms, K)),
            ("BMW", bmw.search(&terms, K)),
        ] {
            assert_same_top_k(&results, &expected, strategy, query);
        }
        println!("|---|---|---:|---:|---:|");
    }
    Ok(())
}

/// Prints one markdown table row.
fn row(query: &str, strategy: &str, docs: usize, p50: f64, p95: f64) {
    println!("| {query} | {strategy} | {docs} | {p50:.1} | {p95:.1} |");
}

/// Runs `run` (warm-up first) and returns the documents scored and the p50/p95
/// wall time in microseconds.
fn measure(runs: usize, mut run: impl FnMut() -> (Vec<ScoredDoc>, usize)) -> (usize, f64, f64) {
    for _ in 0..WARMUP {
        black_box(run());
    }
    let mut samples = Vec::with_capacity(runs);
    let mut docs_scored = 0;
    let mut checksum = 0_u64;
    for _ in 0..runs {
        let start = Instant::now();
        let (results, scored) = run();
        samples.push(start.elapsed().as_secs_f64() * 1e6);
        docs_scored = scored;
        // Consume the result so the search cannot be optimized away.
        checksum += results.iter().map(|doc| u64::from(doc.doc_id)).sum::<u64>();
    }
    black_box(checksum);
    samples.sort_by(f64::total_cmp);
    (
        docs_scored,
        percentile(&samples, 50.0),
        percentile(&samples, 95.0),
    )
}

/// Nearest-rank percentile of an ascending sample.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // The rank is a small positive count; f64 is exact far below 2^53.
fn percentile(sorted: &[f64], percent: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((percent / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// Asserts that `actual` matches the exhaustive top-k.
fn assert_same_top_k(actual: &[ScoredDoc], expected: &[ScoredDoc], strategy: &str, query: &str) {
    assert_eq!(
        actual.len(),
        expected.len(),
        "{strategy} {query:?}: result length"
    );
    for (rank, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(
            actual.doc_id, expected.doc_id,
            "{strategy} {query:?}: document id at rank {rank}"
        );
        assert!(
            (actual.score - expected.score).abs() <= 1e-6,
            "{strategy} {query:?}: score at rank {rank}: expected {}, got {}",
            expected.score,
            actual.score
        );
    }
}
