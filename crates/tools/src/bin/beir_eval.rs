//! BM25 retrieval over a BEIR collection, written as a TREC run file.
//!
//! Indexes `title + ". " + text` for every corpus document, searches each
//! query, and writes `qid Q0 docid rank score bm25` lines so the Python
//! evaluation CLI (`python -m eval.cli`) can score the run against BEIR
//! qrels. The tokenizer is `browspriv_engine::tokenize`; no stemming or
//! stopword removal is applied.

use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use browspriv_engine::{Bm25, Bm25Params, InMemoryIndex, tokenize};

/// Parsed command-line arguments.
struct Args {
    corpus: PathBuf,
    queries: PathBuf,
    out: PathBuf,
    k1: f32,
    b: f32,
    hits: usize,
}

/// Parses `--flag value` pairs; every flag is required except `--k1`,
/// `--b` and `--hits`.
fn parse_args() -> Result<Args, String> {
    let mut corpus = None;
    let mut queries = None;
    let mut out = None;
    let mut k1 = Bm25Params::default().k1;
    let mut b = Bm25Params::default().b;
    let mut hits = 1000_usize;

    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--corpus" => corpus = Some(PathBuf::from(value)),
            "--queries" => queries = Some(PathBuf::from(value)),
            "--out" => out = Some(PathBuf::from(value)),
            "--k1" => {
                k1 = value
                    .parse()
                    .map_err(|_| format!("invalid --k1: {value}"))?;
            }
            "--b" => {
                b = value.parse().map_err(|_| format!("invalid --b: {value}"))?;
            }
            "--hits" => {
                hits = value
                    .parse()
                    .map_err(|_| format!("invalid --hits: {value}"))?;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if !(0.0..=1.0).contains(&b) {
        return Err(format!("--b must be in [0, 1], got {b}"));
    }
    if k1 < 0.0 {
        return Err(format!("--k1 must be non-negative, got {k1}"));
    }
    if hits == 0 {
        return Err("--hits must be positive".to_owned());
    }

    Ok(Args {
        corpus: corpus.ok_or("missing --corpus")?,
        queries: queries.ok_or("missing --queries")?,
        out: out.ok_or("missing --out")?,
        k1,
        b,
        hits,
    })
}

/// Calls `visit` with every non-blank JSON object line of a JSONL file.
fn for_each_json_line(
    path: &Path,
    mut visit: impl FnMut(&serde_json::Value) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let reader = BufReader::new(File::open(path)?);
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&line)
            .map_err(|error| format!("{}:{}: {error}", path.display(), index + 1))?;
        visit(&value)?;
    }
    Ok(())
}

/// One query: its id and raw text.
struct Query {
    id: String,
    text: String,
}

/// Reads a BEIR `queries.jsonl` file.
fn read_queries(path: &Path) -> Result<Vec<Query>, Box<dyn Error>> {
    let mut queries = Vec::new();
    for_each_json_line(path, |value| {
        let id = value["_id"]
            .as_str()
            .ok_or("query record without a string _id")?
            .to_owned();
        let text = value["text"].as_str().unwrap_or_default().to_owned();
        queries.push(Query { id, text });
        Ok(())
    })?;
    Ok(queries)
}

/// Indexes a BEIR `corpus.jsonl` file.
///
/// Returns the index and the corpus id of every document, by internal
/// document id. Duplicate corpus ids are rejected: they would make the
/// qrels ambiguous.
fn build_index(path: &Path) -> Result<(InMemoryIndex, Vec<String>), Box<dyn Error>> {
    let mut index = InMemoryIndex::new();
    let mut ids: Vec<String> = Vec::new();
    let mut seen: HashMap<String, u32> = HashMap::new();

    for_each_json_line(path, |value| {
        let id = value["_id"]
            .as_str()
            .ok_or("corpus record without a string _id")?
            .to_owned();
        let doc_id = u32::try_from(ids.len()).map_err(|_| "corpus is too large for u32 ids")?;
        if seen.insert(id.clone(), doc_id).is_some() {
            return Err(format!("duplicate corpus id: {id}").into());
        }

        let title = value["title"].as_str().unwrap_or_default();
        let text = value["text"].as_str().unwrap_or_default();
        let combined = if title.is_empty() {
            text.to_owned()
        } else {
            format!("{title}. {text}")
        };

        index.add_document(doc_id, &combined);
        ids.push(id);
        Ok(())
    })?;

    Ok((index, ids))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args().map_err(|message| {
        format!("{message}\nusage: beir_eval --corpus FILE --queries FILE --out FILE [--k1 F] [--b F] [--hits N]")
    })?;

    let (index, corpus_ids) = build_index(&args.corpus)?;
    let queries = read_queries(&args.queries)?;
    let bm25 = Bm25::new(
        &index,
        Bm25Params {
            k1: args.k1,
            b: args.b,
        },
    );

    let mut out = BufWriter::new(File::create(&args.out)?);
    let mut run_lines = 0_usize;
    let mut empty_queries = 0_usize;

    for query in &queries {
        let terms: Vec<String> = tokenize(&query.text)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect();
        if terms.is_empty() {
            empty_queries += 1;
            continue;
        }
        let results = bm25.search(&terms, args.hits);
        if results.is_empty() {
            empty_queries += 1;
        }
        for (rank, hit) in results.iter().enumerate() {
            let doc_id = hit.doc_id as usize;
            writeln!(
                out,
                "{} Q0 {} {} {:.6} bm25",
                query.id,
                corpus_ids[doc_id],
                rank + 1,
                hit.score
            )?;
            run_lines += 1;
        }
    }
    out.flush()?;

    eprintln!(
        "{}: {} docs, {} queries ({} with no hits), {} run lines, k1={} b={}",
        args.out.display(),
        index.doc_count(),
        queries.len(),
        empty_queries,
        run_lines,
        args.k1,
        args.b
    );
    Ok(())
}
