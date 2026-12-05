//! Search the parsed clinical-trial store with BM25 and print the top hits.
//!
//! Streams `docs.jsonl.zst` from a parsed index directory, indexes
//! `brief_title + summary + eligibility_text + conditions` for every trial,
//! and prints rank, NCT id, score and a title snippet for the query.
//!
//! `nct_index.json.zst` (the NCT id to line-number map) is not needed here:
//! `nct_id` travels in every document record, so a single streaming pass
//! already knows which trial each hit belongs to.

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use browspriv_engine::{Bm25, Bm25Params, InMemoryIndex, tokenize};

/// Parsed command-line arguments.
struct Args {
    index: PathBuf,
    query: String,
    k: usize,
}

/// Parses `--flag value` pairs: `--index` and `--query` are required,
/// `--k` defaults to 10.
fn parse_args() -> Result<Args, String> {
    let mut index = None;
    let mut query = None;
    let mut k = 10_usize;

    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--index" => index = Some(PathBuf::from(value)),
            "--query" => query = Some(value),
            "--k" => k = value.parse().map_err(|_| format!("invalid --k: {value}"))?,
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if k == 0 {
        return Err("--k must be positive".to_owned());
    }

    Ok(Args {
        index: index.ok_or("missing --index")?,
        query: query.ok_or("missing --query")?,
        k,
    })
}

/// Truncates `text` to at most `max` characters, appending `...` when cut.
fn snippet(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}...", &text[..cut]),
        None => text.to_owned(),
    }
}

/// The in-memory search structure over the parsed trial store.
struct Store {
    index: InMemoryIndex,
    nct_ids: Vec<String>,
    titles: Vec<String>,
}

/// Streams `docs.jsonl.zst` and indexes the searchable fields of each trial.
fn load_store(dir: &Path) -> Result<Store, Box<dyn Error>> {
    let path = dir.join("docs.jsonl.zst");
    let decoder = zstd::stream::read::Decoder::new(File::open(&path)?)?;
    let reader = BufReader::new(decoder);

    let mut store = Store {
        index: InMemoryIndex::new(),
        nct_ids: Vec::new(),
        titles: Vec::new(),
    };

    for (line_no, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&line)
            .map_err(|error| format!("{}:{}: {error}", path.display(), line_no + 1))?;

        let doc_id =
            u32::try_from(store.nct_ids.len()).map_err(|_| "store is too large for u32 ids")?;
        let nct_id = value["nct_id"].as_str().unwrap_or_default().to_owned();
        let title = value["brief_title"].as_str().unwrap_or_default().to_owned();

        let mut text = String::new();
        text.push_str(&title);
        for field in ["summary", "eligibility_text"] {
            if let Some(part) = value[field].as_str() {
                text.push(' ');
                text.push_str(part);
            }
        }
        if let Some(conditions) = value["conditions"].as_array() {
            for condition in conditions {
                if let Some(condition) = condition.as_str() {
                    text.push(' ');
                    text.push_str(condition);
                }
            }
        }

        store.index.add_document(doc_id, &text);
        store.nct_ids.push(nct_id);
        store.titles.push(title);
    }

    Ok(store)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args().map_err(|message| {
        format!("{message}\nusage: trial_search --index DIR --query TEXT [--k N]")
    })?;

    let store = load_store(&args.index)?;
    let terms: Vec<String> = tokenize(&args.query)
        .into_iter()
        .map(|token| token.term.into_owned())
        .collect();
    if terms.is_empty() {
        eprintln!("query has no searchable terms: {}", args.query);
        return Ok(());
    }

    let bm25 = Bm25::new(&store.index, Bm25Params::default());
    let results = bm25.search(&terms, args.k);

    println!(
        "{} documents indexed, query: {}",
        store.index.doc_count(),
        args.query
    );
    for (rank, hit) in results.iter().enumerate() {
        let doc_id = hit.doc_id as usize;
        println!(
            "{:>3}  {}  {:>10.4}  {}",
            rank + 1,
            store.nct_ids[doc_id],
            hit.score,
            snippet(&store.titles[doc_id], 80)
        );
    }
    Ok(())
}
