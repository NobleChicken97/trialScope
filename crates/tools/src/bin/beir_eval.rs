//! BM25 retrieval over a BEIR collection, written as a TREC run file.
//!
//! Indexes `title + ". " + text` for every corpus document, searches each
//! query, and writes `qid Q0 docid rank score bm25` lines so the Python
//! evaluation CLI (`python -m eval.cli`) can score the run against BEIR
//! qrels. The tokenizer is `browspriv_engine::tokenize`; `--analysis`
//! optionally adds stopword removal and/or stemming (default `none`, which
//! applies neither).
//!
//! With `--bm25f` the title and text are indexed as two fields and scored by
//! [`Bm25f`] instead, with `--title-weight` and `--body-weight` (both
//! default `1.0`); run lines are tagged `bm25f`.
//!
//! One analyzer and one query policy: the index builder and the server's
//! query expansion use the same `browspriv_engine::tokenize`, and a term
//! repeated in the query is scored once, the rule the served `Retriever`
//! applies. An evaluator that splits `AMP-activated` differently or scores a
//! repeated term twice would rank a different document set than the product
//! (docs/logs/CP-PARITY.md).
//!
//! The query planner (`browspriv_engine::planning`) is applied by default:
//! stopwords are dropped and, on collections of 1,000+ documents, terms
//! whose mean per-field document frequency exceeds `--max-df-fraction`
//! (default 0.5) are dropped. This is the same rule the server applies, so
//! the two paths retrieve the same terms. `--no-planner` reproduces the
//! pre-planner runs for comparison.
//!
//! With `--spell`, each query's analyzed terms are passed through the same
//! engine corrector the server uses (`browspriv_engine::spell`), with the
//! in-memory index vocabulary and document frequencies, before scoring.
//! Corrections are logged to stderr as `[spell] <qid> <from>-><to> ...` and
//! counted in the summary line. This is an offline measurement of the
//! zero-results "did you mean" path, not a change to default scoring.

use std::collections::{HashMap, HashSet};
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use browspriv_engine::planning::{self, TermPolicy};
use browspriv_engine::{
    AnalyzerConfig, Bm25, Bm25Params, Bm25f, InMemoryIndex, Stemmer, VocabTerm,
    correct_query_with_df, tokenize, tokenize_with,
};

/// Field id of the title field in a BM25F run.
const TITLE_FIELD: u8 = 0;

/// Field id of the body (text) field in a BM25F run.
const BODY_FIELD: u8 = 1;

/// Parsed command-line arguments.
struct Args {
    corpus: PathBuf,
    queries: PathBuf,
    out: PathBuf,
    k1: f32,
    b: f32,
    hits: usize,
    analysis: AnalyzerConfig,
    bm25f: bool,
    title_weight: f32,
    body_weight: f32,
    planner: bool,
    max_df_fraction: f32,
    spell: bool,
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
/// `--b`, `--hits`, `--analysis`, `--bm25f`, `--title-weight`,
/// `--body-weight`, `--no-planner` and `--spell`.
#[allow(clippy::too_many_lines)] // One linear flag loop; splitting it hides the parse order.
fn parse_args() -> Result<Args, String> {
    let mut corpus = None;
    let mut queries = None;
    let mut out = None;
    let mut k1 = Bm25Params::default().k1;
    let mut b = Bm25Params::default().b;
    let mut hits = 1000_usize;
    let mut analysis = AnalyzerConfig::NONE;
    let mut bm25f = false;
    let mut title_weight = 1.0_f32;
    let mut body_weight = 1.0_f32;
    let mut planner = true;
    let mut max_df_fraction = planning::DEFAULT_MAX_DF_FRACTION;
    let mut spell = false;

    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        if flag == "--bm25f" {
            bm25f = true;
            continue;
        }
        if flag == "--no-planner" {
            planner = false;
            continue;
        }
        if flag == "--spell" {
            spell = true;
            continue;
        }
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
            "--max-df-fraction" => {
                max_df_fraction = value
                    .parse()
                    .map_err(|_| format!("invalid --max-df-fraction: {value}"))?;
            }
            "--title-weight" => {
                title_weight = value
                    .parse()
                    .map_err(|_| format!("invalid --title-weight: {value}"))?;
            }
            "--body-weight" => {
                body_weight = value
                    .parse()
                    .map_err(|_| format!("invalid --body-weight: {value}"))?;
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
    if !(0.0..=1.0).contains(&max_df_fraction) {
        return Err(format!(
            "--max-df-fraction must be in [0, 1], got {max_df_fraction}"
        ));
    }
    for (flag, weight) in [
        ("--title-weight", title_weight),
        ("--body-weight", body_weight),
    ] {
        if !weight.is_finite() || weight < 0.0 {
            return Err(format!(
                "{flag} must be finite and non-negative, got {weight}"
            ));
        }
    }

    Ok(Args {
        corpus: corpus.ok_or("missing --corpus")?,
        queries: queries.ok_or("missing --queries")?,
        out: out.ok_or("missing --out")?,
        k1,
        b,
        hits,
        analysis,
        bm25f,
        title_weight,
        body_weight,
        planner,
        max_df_fraction,
        spell,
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

/// Query terms with repeats removed, keeping the first occurrence.
///
/// The served search (`crates/server/src/search.rs`, `Retriever`) keeps a
/// `seen_terms` set and scores a repeated term once. Scoring it twice would
/// weight whatever the query happens to repeat and no longer describe the
/// shipped ranking (docs/logs/CP-PARITY.md).
fn distinct_terms(raw: &str, analysis: AnalyzerConfig) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    tokenize_with(raw, &analysis)
        .into_iter()
        .map(|token| token.term.into_owned())
        .filter(|term| seen.insert(term.clone()))
        .collect()
}

/// Applies the same query planner as the served search path.
///
/// The server plans plain query terms with
/// [`browspriv_engine::planning::plan_terms`], reading each term's posting
/// volume from the segment dictionaries. The evaluator supplies the same
/// volume from the in-memory index (combined postings for BM25, per-field
/// postings and two fields for the BM25F title/body layout), so a run scores
/// exactly the terms a server query would retrieve.
fn planned_terms(
    index: &InMemoryIndex,
    terms: &[String],
    bm25f: bool,
    policy: TermPolicy,
) -> Vec<String> {
    let field_count = if bm25f { 2 } else { 1 };
    let volume = |term: &str| -> u64 {
        if bm25f {
            [TITLE_FIELD, BODY_FIELD]
                .iter()
                .map(|&field| {
                    u64::try_from(index.field_postings(field, term).len()).unwrap_or(u64::MAX)
                })
                .sum()
        } else {
            u64::try_from(index.postings(term).len()).unwrap_or(u64::MAX)
        }
    };
    planning::plan_terms(
        terms,
        u32::try_from(index.doc_count()).unwrap_or(u32::MAX),
        field_count,
        policy,
        volume,
    )
    .terms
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
///
/// With `fields`, the title and the text are indexed as two separate fields
/// (field 0 and 1) for BM25F instead of one concatenated field; empty fields
/// are skipped so they do not count towards the field average length.
fn build_index(
    path: &Path,
    analysis: AnalyzerConfig,
    fields: bool,
) -> Result<(InMemoryIndex, Vec<String>), Box<dyn Error>> {
    let mut index = InMemoryIndex::new();
    let mut ids: Vec<String> = Vec::new();
    let mut seen: HashMap<String, u32> = HashMap::new();
    let analyze = |input: &str| -> String {
        if analysis == AnalyzerConfig::NONE {
            input.to_owned()
        } else {
            tokenize_with(input, &analysis)
                .into_iter()
                .map(|token| token.term.into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        }
    };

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
        if fields {
            let title = analyze(title);
            let text = analyze(text);
            let mut parts: Vec<(u8, &str)> = Vec::new();
            if !title.is_empty() {
                parts.push((TITLE_FIELD, &title));
            }
            if !text.is_empty() {
                parts.push((BODY_FIELD, &text));
            }
            index.add_document_fields(doc_id, &parts);
        } else {
            let combined = if title.is_empty() {
                text.to_owned()
            } else {
                format!("{title}. {text}")
            };
            index.add_document(doc_id, &analyze(&combined));
        }
        ids.push(id);
        Ok(())
    })?;

    Ok((index, ids))
}

/// Builds the spell vocabulary from the in-memory index: every analyzed
/// term with its document frequency, in the index's sorted term order.
fn build_spell_vocab(index: &InMemoryIndex) -> Vec<VocabTerm> {
    index
        .terms()
        .map(|term| VocabTerm {
            term: term.to_owned(),
            doc_freq: u32::try_from(index.document_frequency(term)).unwrap_or(u32::MAX),
        })
        .collect()
}

/// Applies the spell corrector to one query's analyzed terms.
///
/// Correction runs in analyzed space: the corrected query is the analyzed
/// terms joined by spaces, and its tokens are already analyzed index terms,
/// so base tokenization recovers them exactly (re-running the analyzer
/// would stem a second time). Returns the terms to score and the number of
/// fixes applied; each fix is logged to stderr.
fn spell_terms(
    index: &InMemoryIndex,
    spell_vocab: &[VocabTerm],
    query_id: &str,
    analysed_terms: &[String],
) -> (Vec<String>, usize) {
    let analysed = analysed_terms.join(" ");
    let df = |term: &str| -> Option<u32> {
        let freq = index.document_frequency(term);
        (freq > 0).then(|| u32::try_from(freq).unwrap_or(u32::MAX))
    };
    match correct_query_with_df(&analysed, spell_vocab, &df) {
        Some(correction) => {
            for fix in &correction.corrections {
                eprintln!(
                    "[spell] {query_id} {}->{} distance={} doc_freq={}",
                    fix.from, fix.to, fix.distance, fix.doc_freq
                );
            }
            let fixes = correction.corrections.len();
            (
                tokenize(&correction.corrected_query)
                    .into_iter()
                    .map(|token| token.term.into_owned())
                    .collect(),
                fixes,
            )
        }
        None => (analysed_terms.to_vec(), 0),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args().map_err(|message| {
        format!(
            "{message}\nusage: beir_eval --corpus FILE --queries FILE --out FILE [--k1 F] [--b F] [--hits N] [--analysis none|stop|light|porter|stop+light|stop+porter] [--bm25f] [--title-weight F] [--body-weight F] [--max-df-fraction F] [--no-planner] [--spell]"
        )
    })?;

    let (index, corpus_ids) = build_index(&args.corpus, args.analysis, args.bm25f)?;
    let queries = read_queries(&args.queries)?;
    let params = Bm25Params {
        k1: args.k1,
        b: args.b,
    };
    let bm25 = Bm25::new(&index, params);
    let bm25f = args
        .bm25f
        .then(|| Bm25f::new(&index, params, vec![args.title_weight, args.body_weight]));

    let mut out = BufWriter::new(File::create(&args.out)?);
    let mut run_lines = 0_usize;
    let mut empty_queries = 0_usize;
    let policy = if args.planner {
        TermPolicy {
            drop_stopwords: true,
            max_df_fraction: args.max_df_fraction,
        }
    } else {
        TermPolicy::NONE
    };

    // Built once when `--spell` is on, in analyzed term space.
    let spell_vocab: Vec<VocabTerm> = if args.spell {
        build_spell_vocab(&index)
    } else {
        Vec::new()
    };
    let mut spell_corrected_queries = 0_usize;
    let mut spell_corrections = 0_usize;

    for query in &queries {
        let analysed_terms = distinct_terms(&query.text, args.analysis);
        let terms = if args.spell {
            let (terms, fixes) = spell_terms(&index, &spell_vocab, &query.id, &analysed_terms);
            if fixes > 0 {
                spell_corrected_queries += 1;
                spell_corrections += fixes;
            }
            terms
        } else {
            analysed_terms
        };
        let terms = planned_terms(&index, &terms, args.bm25f, policy);
        if terms.is_empty() {
            empty_queries += 1;
            continue;
        }
        let results = match &bm25f {
            Some(scorer) => scorer.search(&terms, args.hits),
            None => bm25.search(&terms, args.hits),
        };
        if results.is_empty() {
            empty_queries += 1;
        }
        let tag = if args.bm25f { "bm25f" } else { "bm25" };
        for (rank, hit) in results.iter().enumerate() {
            let doc_id = hit.doc_id as usize;
            writeln!(
                out,
                "{} Q0 {} {} {:.6} {}",
                query.id,
                corpus_ids[doc_id],
                rank + 1,
                hit.score,
                tag
            )?;
            run_lines += 1;
        }
    }
    out.flush()?;

    eprintln!(
        "{}: {} docs, {} queries ({} with no hits), {} run lines, k1={} b={} analysis={:?}{}{}",
        args.out.display(),
        index.doc_count(),
        queries.len(),
        empty_queries,
        run_lines,
        args.k1,
        args.b,
        args.analysis,
        if args.bm25f {
            format!(
                " bm25f title_weight={} body_weight={}",
                args.title_weight, args.body_weight
            )
        } else {
            String::new()
        },
        if args.spell {
            format!(
                " spell corrected_queries={spell_corrected_queries} corrections={spell_corrections}"
            )
        } else {
            String::new()
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::distinct_terms;
    use browspriv_engine::AnalyzerConfig;

    #[test]
    fn repeated_terms_are_scored_once() {
        assert_eq!(
            distinct_terms("patients patients study of study", AnalyzerConfig::NONE),
            ["patients", "study", "of"]
        );
        let porter = AnalyzerConfig {
            stopwords: false,
            stemming: browspriv_engine::Stemmer::Porter,
        };
        // Deduplication runs after stemming: all three stems are `rate`.
        assert_eq!(distinct_terms("rates rate rating", porter), ["rate"]);
        assert_eq!(
            distinct_terms("!!! ---", AnalyzerConfig::NONE),
            Vec::<String>::new()
        );
    }
}
