# CP4 log - first search

Status: M1-equivalent reached on the sample corpus (full registry snapshot still
blocked by the storage ledger).

## Delivered and verified

- Engine crate (Rust, std-only): biomedical tokenizer with offsets; query parser
  (terms, phrases, -minus, field filters condition:/intervention:/phase:/status:/
  country:/title:); in-memory inverted index; BM25 (Lucene IDF form, params
  {k1,b}, default 1.2/0.75 + lucene_default() 0.9/0.4); exhaustive top-k with
  deterministic tie-break (score desc, doc id asc).
- WAND and MaxScore dynamic pruning: 200-case differential test against the
  exhaustive scorer (same top-k, scores within 1e-6); pruning demonstrated
  (docs_scored 1 of 50 in the crafted case). Block-Max WAND pending on-disk
  block scores.
- Python eval module: nDCG@10, MRR@10, recall@100; TREC/BEIR io; bit-exact
  agreement with the Lucene evaluation script (nfcorpus 0.3218, scifact 0.6789).
- Rust CLI tools: beir_eval (BEIR corpus -> TREC run) and trial_search (sample
  store, query works: 9000 docs indexed; "breast cancer" returns on-topic trials).

## First measured comparison (BEIR test, nDCG@10, same docs/qrels, hits=1000)

| Collection | Lucene BM25 | Ours 0.9/0.4 | Ours 1.2/0.75 |
|---|---|---|---|
| nfcorpus | 0.3218 | 0.2924 | 0.2957 |
| scifact | 0.6789 | 0.6429 | 0.6418 |

Gap: -8.1% relative (nfcorpus) and -5.3% (scifact) at our best config.
Suspected cause: Lucene's analyzer does Porter stemming + stopwords; ours does
neither yet. The ablation is in flight (ADR 003 will record the result).

## Notes

- k1/b tuning barely moves our numbers, so the gap is analysis, not parameters.
- Run files are regenerable under target/bench/ (kept out of data/).
