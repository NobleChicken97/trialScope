# Our BM25 vs the Lucene baseline on BEIR

Date: 2026-12-06. Engine: `browspriv-engine` BM25 (Lucene IDF form) over
`InMemoryIndex`, queried through `crates/tools/src/bin/beir_eval.rs`.
Lucene baseline: Anserini BM25, k1=0.9 b=0.4, from
[`lucene-baseline.md`](lucene-baseline.md).

## Headline

| Collection | Lucene Anserini nDCG@10 | Ours nDCG@10 (0.9/0.4) | Ours nDCG@10 (1.2/0.75) | MRR@10 (0.9/0.4) | recall@100 (0.9/0.4) |
| --- | --- | --- | --- | --- | --- |
| nfcorpus | **0.3218** | 0.2924 | 0.2957 | 0.4990 | 0.2239 |
| scifact | **0.6789** | 0.6429 | 0.6418 | 0.6077 | 0.8626 |

MRR@10 and recall@100 in the headline table are the run at the Lucene
parameter set (k1=0.9, b=0.4) so the whole row is comparable to the
baseline. Both parameter sets, all metrics:

| Collection | k1 / b | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| nfcorpus | 0.9 / 0.4 | 0.2924 | 0.4990 | 0.2239 |
| nfcorpus | 1.2 / 0.75 | 0.2957 | 0.5027 | 0.2248 |
| scifact | 0.9 / 0.4 | 0.6429 | 0.6077 | 0.8626 |
| scifact | 1.2 / 0.75 | 0.6418 | 0.6057 | 0.8626 |

Gap to Lucene (best of our two runs):

| Collection | Lucene | Ours best | Delta | Relative |
| --- | --- | --- | --- | --- |
| nfcorpus | 0.3218 | 0.2957 | -0.0261 | -8.1% |
| scifact | 0.6789 | 0.6429 | -0.0360 | -5.3% |

**Where TrialScope loses:** both collections. Lucene wins nDCG@10 on
nfcorpus and scifact against both parameter sets. Moving from the Lucene
parameters to the IR defaults changes nDCG@10 by +0.0033 on nfcorpus and
-0.0011 on scifact, so the gap is not a k1/b tuning issue.

## Commands

```bash
cargo build --release -p browspriv-tools

# Runs, per collection and parameter set (nfcorpus shown; scifact identical
# with scifact paths and qrels):
./target/release/beir_eval \
  --corpus data/judged/beir/nfcorpus/corpus.jsonl \
  --queries data/judged/beir/nfcorpus/queries.jsonl \
  --out target/bench/runs/nfcorpus-k0.9-b0.4.run \
  --k1 0.9 --b 0.4 --hits 1000

./target/release/beir_eval \
  --corpus data/judged/beir/nfcorpus/corpus.jsonl \
  --queries data/judged/beir/nfcorpus/queries.jsonl \
  --out target/bench/runs/nfcorpus-k1.2-b0.75.run \
  --k1 1.2 --b 0.75 --hits 1000

# Evaluation (same command for every run):
PYTHONPATH=python .venv/bin/python -m eval.cli \
  --run target/bench/runs/nfcorpus-k0.9-b0.4.run \
  --qrels data/judged/beir/nfcorpus/qrels/test.tsv \
  --metrics ndcg@10,mrr@10,recall@100
```

`beir_eval` indexes `title + ". " + text` per corpus document, tokenizes
queries with `browspriv_engine::tokenize`, and writes
`qid Q0 docid rank score bm25` TREC lines (`--hits` defaults to 1000).

## Artifacts

| Artifact | Size |
| --- | --- |
| `target/release/beir_eval` | 677,720 bytes |
| `target/release/trial_search` | 1,056,160 bytes |
| `target/bench/runs/nfcorpus-k0.9-b0.4.run` | 62,936,270 bytes (1,556,507 lines) |
| `target/bench/runs/nfcorpus-k1.2-b0.75.run` | 62,941,566 bytes (1,556,507 lines) |
| `target/bench/runs/scifact-k0.9-b0.4.run` | 36,847,367 bytes (1,090,660 lines) |
| `target/bench/runs/scifact-k1.2-b0.75.run` | 36,855,825 bytes (1,090,660 lines) |

Run files are build artifacts under `target/` and are not committed; the
commands above regenerate them.

## Caveats

- **Analysis is not equivalent, and this is the main caveat.** Our
  tokenizer lowercases and splits on non-alphanumerics with biomedical
  joining rules, and that is all: it does **no stemming and no stopword
  removal**. The Anserini baseline uses Lucene's `DefaultEnglishAnalyzer`,
  which applies **Porter stemming and English stopword removal** on top of
  lowercasing. Stemming conflates `cancer`/`cancers`, `treat`/`treatment`,
  and stopwords are dropped from both documents and queries. This
  difference is expected to explain the gap above (it also changes token
  counts, average document length and therefore BM25 length
  normalization), but that is an explanation, not a measurement: no
  ablation isolating the analyzer has been run yet.
- Same documents and same text assembly as the Lucene run
  (`title + ". " + text`), same test qrels, same `--hits 1000`.
- Only the BEIR test split is evaluated (`qrels/test.tsv`); train/dev
  judgments are ignored, matching the Lucene baseline.
- nDCG@10 uses the identical formula on both sides (raw gain,
  `log2(rank + 1)` discount, rank from 1, truncated at 10,
  qrels-only queries count as 0): `python/eval/metrics.py` documents it as
  the same formula as `scripts/eval_ndcg.py`, which produced the Lucene
  numbers.
- The Lucene baseline is Anserini directly, not Pyserini (a deliberate
  deviation documented in `lucene-baseline.md`); both are Lucene BM25 with
  k1=0.9 b=0.4.
- Our run files contain every query in `queries.jsonl` (3237 nfcorpus,
  1109 scifact); the qrels-driven evaluator skips unjudged queries (2727
  and 809), so the means are over the same judged query sets as Lucene
  (323 and 300).
- 15 of the 323 judged nfcorpus queries have no hits in either system
  (single terms absent from the corpus) and score 0.
- The parameters are fixed, not tuned, so no cross-validation or variance
  across folds is reported. The engine is deterministic (ties break by
  document id), so a rerun reproduces these numbers exactly.
