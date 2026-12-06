//! Benchmarks pre- vs post-filtering of attribute filters on the trial index.
//!
//! Runs a fixed query set with the same attribute filter (recruiting-ish
//! status, phase 2 or 3, a 40-year-old patient) in both modes, times every
//! search after a warmup, and compares the returned top-10. Post-filtering
//! retrieves the top [`POST_FILTER_POOL`] documents before filtering, so it
//! trades recall for not paying the filter cost on every posting.
//!
//! Usage: `cargo run --release -p browspriv-server --bin filter_bench`

use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

use browspriv_indexer::attributes::{
    PHASE_2, PHASE_3, STATUS_ENROLLING_BY_INVITATION, STATUS_RECRUITING,
};
use browspriv_server::search::{
    AttributeFilter, FilterMode, POST_FILTER_POOL, rank, rank_with_pool,
};
use browspriv_server::state::{AppState, DEFAULT_INDEX_DIR, DEFAULT_RULES_DIR, DEFAULT_STORE_DIR};

/// Queries measured for every mode.
const QUERIES: [&str; 4] = ["cancer", "diabetes", "breast cancer", "asthma"];

/// Timed runs per query and mode, after the warmup.
const RUNS: usize = 200;

/// Warmup runs per query and mode, not timed.
const WARMUP: usize = 10;

/// Result depth compared across modes.
const TOP: usize = 10;

/// Patient age used by the filter: 40 years in days.
const AGE_DAYS: u32 = 40 * 365;

fn main() -> Result<(), Box<dyn Error>> {
    let state = AppState::load(DEFAULT_INDEX_DIR, DEFAULT_STORE_DIR, DEFAULT_RULES_DIR)?;
    let filter = strict_filter();
    print_filter_summary(&state, filter);
    print_latency(&state, filter)?;
    print_agreement(&state, filter)?;
    print_pool_sweep(&state, filter)?;
    print_selectivity_latency(&state, filter)?;
    Ok(())
}

/// The filter measured throughout: recruiting-ish status, phase 2 or 3, and a
/// 40-year-old patient.
fn strict_filter() -> AttributeFilter {
    AttributeFilter {
        status_mask: Some((1u16 << STATUS_RECRUITING) | (1u16 << STATUS_ENROLLING_BY_INVITATION)),
        phase_mask: Some(PHASE_2 | PHASE_3),
        age_days: Some(AGE_DAYS),
        ..AttributeFilter::default()
    }
}

/// Number of documents that satisfy `filter`.
fn matching_count(state: &AppState, filter: AttributeFilter) -> usize {
    (0..state.attributes.doc_count())
        .filter(|&doc_id| filter.matches(&state.attributes, doc_id))
        .count()
}

/// Prints the index size and how selective the filter is.
fn print_filter_summary(state: &AppState, filter: AttributeFilter) {
    let matching = matching_count(state, filter);
    println!(
        "index: {} documents; filter: status in {{recruiting, enrolling_by_invitation}}, \
         phase 2 or 3, age {AGE_DAYS}d",
        state.document_count()
    );
    println!(
        "matching documents: {matching} / {} ({:.1}%)",
        state.document_count(),
        ratio(matching, state.document_count()) * 100.0
    );
}

/// Times every query in both modes and prints p50/p95/min/max.
fn print_latency(state: &AppState, filter: AttributeFilter) -> Result<(), Box<dyn Error>> {
    println!(
        "\nLatency in ms ({RUNS} timed runs after {WARMUP} warmup runs, k = {TOP})\n\
         {:<14} {:<5} {:>8} {:>8} {:>8} {:>8}",
        "query", "mode", "p50", "p95", "min", "max"
    );
    for query in QUERIES {
        for mode in [FilterMode::Pre, FilterMode::Post] {
            let mut samples = time_runs(state, query, filter, mode)?;
            samples.sort_unstable();
            println!(
                "{:<14} {:<5} {:>8.3} {:>8.3} {:>8.3} {:>8.3}",
                format!("{query:?}"),
                format!("{mode:?}"),
                millis(percentile(&samples, 50)),
                millis(percentile(&samples, 95)),
                millis(samples[0]),
                millis(samples[samples.len() - 1]),
            );
        }
    }
    Ok(())
}

/// Prints the top-10 overlap at the default post-filter pool.
fn print_agreement(state: &AppState, filter: AttributeFilter) -> Result<(), Box<dyn Error>> {
    println!(
        "\nTop-10 agreement (post-filter pool = {POST_FILTER_POOL})\n\
         {:<14} {:>6} {:>8} {:>7} {:>10} {:>14}",
        "query", "pre", "post/ret", "common", "deepest_pre", "missing_pre_ranks"
    );
    for query in QUERIES {
        let pre = rank(state, query, TOP, Some((filter, FilterMode::Pre)))?;
        let post = rank(state, query, TOP, Some((filter, FilterMode::Post)))?;
        let unfiltered = rank(state, query, state.document_count(), None)?;
        let unfiltered_rank = |doc_id: u32| {
            unfiltered
                .iter()
                .position(|(id, _)| *id == doc_id)
                .map_or(0, |position| position + 1)
        };
        let deepest = pre
            .iter()
            .map(|(doc_id, _)| unfiltered_rank(*doc_id))
            .max()
            .unwrap_or(0);
        let missing: Vec<String> = pre
            .iter()
            .filter(|(doc_id, _)| !post.iter().any(|(other, _)| other == doc_id))
            .map(|(doc_id, _)| unfiltered_rank(*doc_id).to_string())
            .collect();
        println!(
            "{:<14} {:>6} {:>8} {:>7} {:>10} {:>14}",
            format!("{query:?}"),
            pre.len(),
            post.len(),
            common_docs(&pre, &post),
            deepest,
            if missing.is_empty() {
                "-".to_owned()
            } else {
                missing.join(",")
            }
        );
    }
    Ok(())
}

/// Shows how post-filter recall degrades as the pre-filter pool shrinks.
fn print_pool_sweep(state: &AppState, filter: AttributeFilter) -> Result<(), Box<dyn Error>> {
    println!("\nTop-10 recall vs post-filter pool (common/returned of 10)");
    let pools = [50_usize, 100, 250, POST_FILTER_POOL];
    print!("{:<14}", "query");
    for pool in pools {
        print!(" {:>12}", format!("pool={pool}"));
    }
    println!();
    for query in QUERIES {
        let pre = rank(state, query, TOP, Some((filter, FilterMode::Pre)))?;
        print!("{:<14}", format!("{query:?}"));
        for pool in pools {
            let post = rank_with_pool(state, query, TOP, Some((filter, FilterMode::Post)), pool)?;
            print!(
                " {:>12}",
                format!("{}/{}", common_docs(&pre, &post), post.len())
            );
        }
        println!();
    }
    Ok(())
}

/// Compares both modes across filter selectivities on one query.
fn print_selectivity_latency(
    state: &AppState,
    filter: AttributeFilter,
) -> Result<(), Box<dyn Error>> {
    println!("\nLatency by filter selectivity (query \"cancer\", ms)");
    println!(
        "{:<10} {:>9} {:<5} {:>8} {:>8}",
        "profile", "matching", "mode", "p50", "p95"
    );
    let profiles = [
        ("strict", filter),
        (
            "status",
            AttributeFilter {
                status_mask: filter.status_mask,
                ..AttributeFilter::default()
            },
        ),
        ("all", AttributeFilter::default()),
    ];
    for (name, profile) in profiles {
        let count = matching_count(state, profile);
        for mode in [FilterMode::Pre, FilterMode::Post] {
            let mut samples = time_runs(state, "cancer", profile, mode)?;
            samples.sort_unstable();
            println!(
                "{:<10} {:>9} {:<5} {:>8.3} {:>8.3}",
                name,
                count,
                format!("{mode:?}"),
                millis(percentile(&samples, 50)),
                millis(percentile(&samples, 95)),
            );
        }
    }
    Ok(())
}

/// Times `RUNS` searches of `query` with the filter in `mode`.
fn time_runs(
    state: &AppState,
    query: &str,
    filter: AttributeFilter,
    mode: FilterMode,
) -> Result<Vec<u128>, Box<dyn Error>> {
    for _ in 0..WARMUP {
        black_box(rank(state, query, TOP, Some((filter, mode)))?);
    }
    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let start = Instant::now();
        let results = rank(state, query, TOP, Some((filter, mode)))?;
        samples.push(start.elapsed().as_nanos());
        black_box(results);
    }
    Ok(samples)
}

/// Number of documents the two rankings share.
fn common_docs(left: &[(u32, f32)], right: &[(u32, f32)]) -> usize {
    left.iter()
        .filter(|(doc_id, _)| right.iter().any(|(other, _)| other == doc_id))
        .count()
}

/// Nearest-rank percentile of a sorted sample.
fn percentile(sorted: &[u128], percent: u32) -> u128 {
    let n = u128::try_from(sorted.len()).expect("sample count fits u128");
    let rank = (u128::from(percent) * n).div_ceil(100).max(1);
    let index = usize::try_from(rank - 1).expect("percentile index fits usize");
    sorted[index.min(sorted.len() - 1)]
}

/// Nanoseconds as milliseconds.
#[allow(clippy::cast_precision_loss)] // Durations stay far below 2^53 ns.
fn millis(nanos: u128) -> f64 {
    nanos as f64 / 1e6
}

/// `part / whole` as a fraction, or `0.0` for an empty whole.
#[allow(clippy::cast_precision_loss)] // Counts stay far below 2^24.
fn ratio(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64
    }
}
