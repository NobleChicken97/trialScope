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

## Analysis ablation

The caveat below is now measured. 8 runs at k1=0.9 b=0.4 with
`beir_eval --analysis none|stop|porter|stop+porter`, same corpora, qrels and
text assembly as above (323 judged nfcorpus queries, 300 scifact). See
[ADR 003](../adr/003-tokenization-and-stemming.md) for the decision.

| Collection | Analysis | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| nfcorpus | none | 0.2924 | 0.4990 | 0.2239 |
| nfcorpus | stop | 0.2944 | 0.4984 | 0.2238 |
| nfcorpus | porter | **0.3091** | **0.5098** | 0.2338 |
| nfcorpus | stop+porter | 0.3091 | 0.5078 | **0.2341** |
| scifact | none | 0.6429 | 0.6077 | 0.8626 |
| scifact | stop | 0.6442 | 0.6075 | 0.8626 |
| scifact | porter | **0.6701** | **0.6349** | 0.8969 |
| scifact | stop+porter | 0.6674 | 0.6321 | **0.8976** |

Remaining gap with the best config (porter; unrounded nDCG@10 0.309144 on
nfcorpus and 0.670148 on scifact):

| Collection | Lucene | Ours (porter) | Delta | Relative | Gap before | Share closed |
| --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | 0.3218 | 0.3091 | -0.0127 | -3.9% | -0.0294 | 57% |
| scifact | 0.6789 | 0.6701 | -0.0088 | -1.3% | -0.0360 | 76% |

Porter stemming explains most of the scifact gap and about half of the
nfcorpus gap. The rest is not analyzer settings in this matrix: Lucene's
`StandardTokenizer` splits hyphenated compounds and units that our
biomedical tokenizer keeps joined, Lucene drops `no`/`not` while we keep
them, and document-length normalization counts different tokens.

## Learned reranker (CP19)

LightGBM LambdaMART over the Porter BM25 top-100 candidates with nine
BM25-derived features (see [ADR 013](../adr/013-reranker-features-and-rust-evaluation.md)).
5-fold topic-level CV, nDCG@10, mean ± std across fold means; "pooled" is
over all judged queries and matches the eval CLI. The final-model column is
the reranked run scored by the eval CLI and is **in-sample** (the model was
trained on these queries), so it is an upper bound, not a held-out result.

| Collection | BM25 | Reranker CV mean ± std | Paired delta | Reranker pooled | Final model (in-sample) |
| --- | --- | --- | --- | --- | --- |
| nfcorpus | 0.3091 | 0.3150 ± 0.0664 | +0.0032 ± 0.0053 | 0.3121 | 0.3375 |
| scifact | 0.6701 | 0.6876 ± 0.0580 | +0.0166 ± 0.0143 | 0.6872 | 0.7821 |

MRR@10 for the in-sample reranked runs: nfcorpus 0.5799 (BM25 0.5098),
scifact 0.7651 (BM25 0.6349). recall@100 is unchanged because reranking only
reorders the same top-100 candidates.

**Where the reranker loses:** on nfcorpus the CV gain (+0.0032 pooled) is
smaller than the fold-to-fold noise (paired delta std 0.0053), so the
reranker is not yet a measured win there. The scifact gain is consistent
across folds. The final-model numbers must not be compared with the Lucene
baseline as if they were held out.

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

# Analysis ablation (8 runs): --analysis none|stop|porter|stop+porter,
# same corpus/query/qrels/evaluation commands, different --out names:
./target/release/beir_eval \
  --corpus data/judged/beir/nfcorpus/corpus.jsonl \
  --queries data/judged/beir/nfcorpus/queries.jsonl \
  --out target/bench/runs/nfcorpus-porter-k0.9-b0.4.run \
  --k1 0.9 --b 0.4 --hits 1000 --analysis porter
```

`beir_eval` indexes `title + ". " + text` per corpus document, tokenizes
queries with `browspriv_engine::tokenize_with` under the selected
`--analysis` (default `none`, which applies no stopword removal and no
stemming), and writes `qid Q0 docid rank score bm25` TREC lines (`--hits`
defaults to 1000). The `none` run is byte-identical to the earlier baseline
run at the same parameters.

## Artifacts

| Artifact | Size |
| --- | --- |
| `target/release/beir_eval` | 710,776 bytes |
| `target/release/trial_search` | 1,059,200 bytes |
| `target/bench/runs/nfcorpus-k0.9-b0.4.run` | 62,936,270 bytes (1,556,507 lines) |
| `target/bench/runs/nfcorpus-k1.2-b0.75.run` | 62,941,566 bytes (1,556,507 lines) |
| `target/bench/runs/scifact-k0.9-b0.4.run` | 36,847,367 bytes (1,090,660 lines) |
| `target/bench/runs/scifact-k1.2-b0.75.run` | 36,855,825 bytes (1,090,660 lines) |

Run files are build artifacts under `target/` and are not committed; the
commands above regenerate them. Ablation runs follow the same pattern as
`target/bench/runs/{collection}-{analysis}-k0.9-b0.4.run`.

## Caveats

- **Analysis is now measured.** Our tokenizer lowercases and splits on
  non-alphanumerics with biomedical joining rules; it does no stemming and
  no stopword removal unless `--analysis` is set. The Anserini baseline uses
  Lucene's `DefaultEnglishAnalyzer`, which applies **Porter stemming and
  English stopword removal** on top of lowercasing. The ablation above
  isolates that difference: Porter stemming recovers 76% of the scifact gap
  and 57% of the nfcorpus gap, and stopwords alone add almost nothing. The
  remaining gap is attributed to tokenizer differences (compound splitting),
  the stopword list (Lucene drops `no`/`not`, we keep them) and
  length-normalization details, not to k1/b tuning - see
  [ADR 003](../adr/003-tokenization-and-stemming.md).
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
