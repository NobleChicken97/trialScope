//! BM25 retrieval over a BEIR collection, written as a TREC run file.
//!
//! Indexes `title + ". " + text` for every corpus document, searches each
//! query, and writes `qid Q0 docid rank score bm25` lines so the Python
//! evaluation CLI (`python -m eval.cli`) can score the run against BEIR
//! qrels. The tokenizer is `browspriv_engine::tokenize`; `--analysis`
//! optionally adds stopword removal and/or stemming (default `none`, which
//! applies neither).

use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use browspriv_engine::{AnalyzerConfig, Bm25, Bm25Params, InMemoryIndex, Stemmer, tokenize_with};

/// Parsed command-line arguments.
struct Args {
    corpus: PathBuf,
    queries: PathBuf,
    out: PathBuf,
    k1: f32,
    b: f32,
    hits: usize,
    analysis: AnalyzerConfig,
}

/// Parses the `--analysis` flag.
fn parse_analysis(value: &str) -> Result<AnalyzerConfig, String> {
    let config = match value {
        "none" => AnalyzerConfig::NONE,
        "stop" => AnalyzerConfig {
            stopwords: true,
            stemming: Stemmer::None,
        },
        "light" => AnalyzerConfig {
            stopwords: false,
            stemming: Stemmer::Light,
        },
        "porter" => AnalyzerConfig {
            stopwords: false,
            stemming: Stemmer::Porter,
        },
        "stop+light" => AnalyzerConfig {
            stopwords: true,
            stemming: Stemmer::Light,
        },
        "stop+porter" => AnalyzerConfig {
            stopwords: true,
            stemming: Stemmer::Porter,
        },
        other => {
            return Err(format!(
                "invalid --analysis: {other} (expected none|stop|light|porter|stop+light|stop+porter)"
            ));
        }
    };
    Ok(config)
}

/// Parses `--flag value` pairs; every flag is required except `--k1`,
/// `--b`, `--hits` and `--analysis`.
fn parse_args() -> Result<Args, String> {
    let mut corpus = None;
    let mut queries = None;
    let mut out = None;
    let mut k1 = Bm25Params::default().k1;
    let mut b = Bm25Params::default().b;
    let mut hits = 1000_usize;
    let mut analysis = AnalyzerConfig::NONE;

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
            "--analysis" => analysis = parse_analysis(&value)?,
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
        analysis,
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

/// Indexes a BEIR `corpus.jsonl` file with `analysis` applied.
///
/// Returns the index and the corpus id of every document, by internal
/// document id. Duplicate corpus ids are rejected: they would make the
/// qrels ambiguous.
///
/// `InMemoryIndex::add_document` tokenizes its input with the base
/// tokenizer, so analysis is applied here first and the terms are joined
/// with single spaces. Terms never contain whitespace, so re-tokenizing the
/// joined text yields exactly the analyzed terms.
fn build_index(
    path: &Path,
    analysis: AnalyzerConfig,
) -> Result<(InMemoryIndex, Vec<String>), Box<dyn Error>> {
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
        let document = if analysis == AnalyzerConfig::NONE {
            combined
        } else {
            tokenize_with(&combined, &analysis)
                .into_iter()
                .map(|token| token.term.into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };

        index.add_document(doc_id, &document);
        ids.push(id);
        Ok(())
    })?;

    Ok((index, ids))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args().map_err(|message| {
        format!(
            "{message}\nusage: beir_eval --corpus FILE --queries FILE --out FILE [--k1 F] [--b F] [--hits N] [--analysis none|stop|light|porter|stop+light|stop+porter]"
        )
    })?;

    let (index, corpus_ids) = build_index(&args.corpus, args.analysis)?;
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
        let terms: Vec<String> = tokenize_with(&query.text, &args.analysis)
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
        "{}: {} docs, {} queries ({} with no hits), {} run lines, k1={} b={} analysis={:?}",
        args.out.display(),
        index.doc_count(),
        queries.len(),
        empty_queries,
        run_lines,
        args.k1,
        args.b,
        args.analysis
    );
    Ok(())
}
