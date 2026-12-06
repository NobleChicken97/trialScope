//! Measures BM25F field weights on the trial index.
//!
//! For four fixed queries, ranks the top 10 with equal weights, with only the
//! title weight doubled, and with the default weights (title `2.0`,
//! eligibility text `1.5`, everything else `1.0`), times every configuration
//! after a warmup and prints the per-query rank changes.
//!
//! Usage: `cargo run --release -p browspriv-server --bin weight_bench`

use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

use browspriv_server::ranking::RankingConfig;
use browspriv_server::search::{POST_FILTER_POOL, rank_with_ranking};
use browspriv_server::state::{AppState, DEFAULT_INDEX_DIR, DEFAULT_RULES_DIR, DEFAULT_STORE_DIR};

/// Queries measured for every configuration.
const QUERIES: [&str; 4] = ["cancer", "diabetes", "breast cancer", "asthma"];

/// Timed runs per query and configuration, after the warmup.
const RUNS: usize = 200;

/// Warmup runs per query and configuration, not timed.
const WARMUP: usize = 10;

/// Result depth compared across configurations.
const TOP: usize = 10;

fn main() -> Result<(), Box<dyn Error>> {
    let state = AppState::load_with_ranking(
        DEFAULT_INDEX_DIR,
        DEFAULT_STORE_DIR,
        DEFAULT_RULES_DIR,
        RankingConfig::default(),
    )?;
    println!(
        "index: {} documents, field weights {}",
        state.document_count(),
        RankingConfig::default()
    );

    let equal = RankingConfig::uniform();
    let mut title_doubled = RankingConfig::uniform();
    title_doubled.apply_entry("title=2")?;
    let default = RankingConfig::default();
    let configs: [(&str, &RankingConfig); 3] = [
        ("equal", &equal),
        ("title2", &title_doubled),
        ("default", &default),
    ];

    print_latency(&state, &configs)?;
    print_rank_changes(&state, &configs)?;
    Ok(())
}

/// Times every query in every configuration and prints p50/p95.
fn print_latency(
    state: &AppState,
    configs: &[(&str, &RankingConfig)],
) -> Result<(), Box<dyn Error>> {
    println!(
        "\nLatency in ms ({RUNS} timed runs after {WARMUP} warmup runs, k = {TOP})\n\
         {:<14} {:<8} {:>8} {:>8}",
        "query", "config", "p50", "p95"
    );
    for query in QUERIES {
        for (name, config) in configs {
            let mut samples = time_runs(state, query, config)?;
            samples.sort_unstable();
            println!(
                "{:<14} {:<8} {:>8.3} {:>8.3}",
                format!("{query:?}"),
                name,
                millis(percentile(&samples, 50)),
                millis(percentile(&samples, 95)),
            );
        }
    }
    Ok(())
}

/// Prints the top-10 rank of every document per configuration.
fn print_rank_changes(
    state: &AppState,
    configs: &[(&str, &RankingConfig)],
) -> Result<(), Box<dyn Error>> {
    for query in QUERIES {
        let rankings = configs
            .iter()
            .map(|(_, config)| top_docs(state, query, config))
            .collect::<Result<Vec<_>, _>>()?;
        println!(
            "\nTop-10 ranks for {query:?} ({}; - = outside the top 10)",
            configs
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(" / ")
        );
        let mut ids: Vec<u32> = Vec::new();
        for ranking in &rankings {
            for id in ranking {
                if !ids.contains(id) {
                    ids.push(*id);
                }
            }
        }
        for id in ids {
            let ranks: Vec<String> = rankings
                .iter()
                .map(|ranking| {
                    ranking
                        .iter()
                        .position(|other| other == &id)
                        .map_or_else(|| "-".to_owned(), |position| (position + 1).to_string())
                })
                .collect();
            println!(
                "{:<12} {:>6} {:>6} {:>6} {}",
                state.docs[usize::try_from(id).expect("document id fits usize")].nct_id,
                ranks[0],
                ranks[1],
                ranks[2],
                if ranks[0] == ranks[2] { "" } else { "changed" }
            );
        }
    }
    Ok(())
}

/// Top-`TOP` document ids of `query` under `config`.
fn top_docs(
    state: &AppState,
    query: &str,
    config: &RankingConfig,
) -> Result<Vec<u32>, Box<dyn Error>> {
    Ok(
        rank_with_ranking(state, query, TOP, None, POST_FILTER_POOL, config)?
            .into_iter()
            .map(|(doc_id, _)| doc_id)
            .collect(),
    )
}

/// Times `RUNS` rankings of `query` under `config`.
fn time_runs(
    state: &AppState,
    query: &str,
    config: &RankingConfig,
) -> Result<Vec<u128>, Box<dyn Error>> {
    for _ in 0..WARMUP {
        black_box(rank_with_ranking(
            state,
            query,
            TOP,
            None,
            POST_FILTER_POOL,
            config,
        )?);
    }
    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let start = Instant::now();
        let results = rank_with_ranking(state, query, TOP, None, POST_FILTER_POOL, config)?;
        samples.push(start.elapsed().as_nanos());
        black_box(results);
    }
    Ok(samples)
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
