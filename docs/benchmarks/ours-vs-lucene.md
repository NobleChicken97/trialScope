# Our BM25 vs the Lucene baseline on BEIR

Date: 2026-12-06. Engine: `browspriv-engine` BM25 (Lucene IDF form) over
`InMemoryIndex`, queried through `crates/tools/src/bin/beir_eval.rs`.
Lucene baseline: Anserini BM25, k1=0.9 b=0.4, from
[`lucene-baseline.md`](lucene-baseline.md).

> **Current numbers:** the headline, ablation and paired tables below predate
> the 2026-12-09 analyzer unification and the switch of `beir_eval` to the
> served duplicate-term rule. The re-baselined tables are at the end, under
> [Post-analyzer-unification re-baseline](#post-analyzer-unification-re-baseline-2026-12-09).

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

## Confidence intervals and paired tests (Wave 1, item G2)

Date: 2026-12-09. Tool: `python/eval/significance.py`, driven through
`python -m eval.cli --significance`. The resampling unit is the **query**, not
the document: documents inside one query share a ranking and are not
independent, so a document-level bootstrap would understate the variance. The
interval is the percentile interval from 10,000 query-bootstrap resamples with
seed 42, and both systems are scored on the same resample every time, so
between-query difficulty cancels out of the delta. `p` is the two-sided paired
bootstrap p-value (add-one corrected, so it is never exactly 0); the last
column is a separate sign-flip permutation test on the per-query deltas. Cohen's
d_z is the mean delta expressed in units of its own standard deviation.

Our run files are build artifacts and are not committed, so the comparison was
produced by regenerating them first:

```bash
cargo build --release --offline -p browspriv-tools
mkdir -p target/bench/runs
./target/release/beir_eval \
  --corpus data/judged/beir/nfcorpus/corpus.jsonl \
  --queries data/judged/beir/nfcorpus/queries.jsonl \
  --out target/bench/runs/nfcorpus-porter-k0.9-b0.4.run \
  --k1 0.9 --b 0.4 --hits 1000 --analysis porter
PYTHONPATH=python .venv/bin/python -m eval.cli \
  --run target/bench/runs/nfcorpus-porter-k0.9-b0.4.run \
  --baseline data/lucene/runs/nfcorpus-bm25.run.tsv \
  --qrels data/judged/beir/nfcorpus/qrels/test.tsv \
  --metrics ndcg@10,mrr@10,recall@100 --significance
```

The same two commands with `scifact` paths produce the scifact tables. The
regenerated point estimates reproduce the tables above exactly (nfcorpus 0.3091
/ 0.5098 / 0.2338; scifact 0.6701 / 0.6349 / 0.8969), so this compares the same
systems as the headline.

### nfcorpus, 323 judged queries

| Metric | Ours (95% CI) | Lucene (95% CI) | Delta (ours - Lucene) [95% CI] | p permutation |
| --- | --- | --- | --- | --- |
| nDCG@10 | 0.3091 [0.276, 0.344] | 0.3218 [0.288, 0.357] | -0.0126 [-0.024, -0.003] (p=0.0026) | 0.0059 |
| MRR@10 | 0.5098 [0.462, 0.559] | 0.5238 [0.476, 0.572] | -0.0140 [-0.031, 0.002] (p=0.092) | 0.104 |
| recall@100 | 0.2338 [0.207, 0.262] | 0.2457 [0.218, 0.275] | -0.0119 [-0.023, -0.003] (p=0.0016) | 0.0036 |

### scifact, 300 judged queries

| Metric | Ours (95% CI) | Lucene (95% CI) | Delta (ours - Lucene) [95% CI] | p permutation |
| --- | --- | --- | --- | --- |
| nDCG@10 | 0.6701 [0.624, 0.714] | 0.6789 [0.634, 0.721] | -0.0088 [-0.023, 0.005] (p=0.23) | 0.246 |
| MRR@10 | 0.6349 [0.585, 0.682] | 0.6457 [0.598, 0.692] | -0.0107 [-0.029, 0.006] (p=0.21) | 0.238 |
| recall@100 | 0.8969 [0.862, 0.929] | 0.9253 [0.895, 0.954] | -0.0284 [-0.049, -0.009] (p=0.0022) | 0.0049 |

### What the intervals change

- The nfcorpus nDCG@10 lead is real but small: the paired delta excludes 0
  ([-0.024, -0.003], p = 0.0026) and d_z = -0.13. The nfcorpus MRR@10 gap is
  not distinguishable from a tie ([-0.031, 0.002], p = 0.092), and a bootstrap
  interval that straddles 0 in a paired test means exactly that.
- On scifact, the nDCG@10 and MRR@10 gaps in the headline table are **not
  statistically distinguishable from zero** at 95%: [-0.023, 0.005] and
  [-0.029, 0.006], p = 0.23 and 0.21. "Lucene wins both collections" holds for
  the point estimates and for scifact recall@100 ([-0.049, -0.009], p = 0.0022),
  but 300 judged queries do not resolve the scifact nDCG@10/MRR@10 difference.
- The marginal intervals in the Ours/Lucene columns are about +/-0.03 wide and
  overlap heavily. That overlap is *not* a tie test: comparing two marginal
  intervals has less power than the paired test, which is why the delta column,
  not the overlap, is the evidence.
- Effect sizes are small and consistently negative: d_z = -0.13 / -0.09 / -0.13
  on nfcorpus and -0.07 / -0.07 / -0.16 on scifact. A significant p with
  d_z = -0.07 says the direction is reliable, not that the gap matters in
  practice; both numbers belong in a claim.

### Multiplicity across the six tests

Six tests appear above (three metrics x two collections). Holm-Bonferroni
controls the family-wise error rate under any dependence; Benjamini-Hochberg
controls the false discovery rate. Adjusted values, same row order:

| Collection | Metric | p | Holm | BH |
| --- | --- | --- | --- | --- |
| nfcorpus | nDCG@10 | 0.0026 | 0.0110 | 0.0052 |
| nfcorpus | MRR@10 | 0.092 | 0.275 | 0.138 |
| nfcorpus | recall@100 | 0.0016 | 0.0096 | 0.0052 |
| scifact | nDCG@10 | 0.23 | 0.42 | 0.23 |
| scifact | MRR@10 | 0.21 | 0.42 | 0.23 |
| scifact | recall@100 | 0.0022 | 0.0110 | 0.0052 |

The three deltas whose interval excludes zero survive Holm correction
(0.0096-0.011); the other three do not. Any claim that spans more than one
metric or collection should quote the corrected value, not the raw one.

### Note on the artifact sizes above

The regenerated run files are larger than the sizes in the Artifacts table:
nfcorpus 1,643,103 lines / 66.5 MB (recorded there: 1,556,507 lines / 62.9 MB)
and scifact 1,104,905 lines (recorded: 1,090,660). Every scored metric matches to
four decimals, so the numbers in this document stand, but the Artifacts table's
sizes are stale and should be refreshed the next time the runs are regenerated.

## Post-analyzer-unification re-baseline (2026-12-09)

The engine's tokenizer is now the only analyzer: the segment index uses it
too, so every number below describes the index the product serves, not only
the `InMemoryIndex` evaluator. `beir_eval` also scores a repeated query term
once, the served `Retriever`'s rule; before this change a term repeated in
the query was scored once per occurrence. See
[CP-PARITY](../logs/CP-PARITY.md) for the bug and the resolution. Every
number in the sections above predates this change and is kept as history.
The repeated-term rule barely moves these short-query collections
(nfcorpus +0.0004, scifact +0.0013 nDCG@10); it matters on TREC CT 2021,
whose queries are long vignettes (see
[trec-collections.md](trec-collections.md)).

Commands are unchanged; only `beir_eval`'s output moved. All runs below use
`--hits 1000` and the same text assembly (`title + ". " + text`), qrels and
metric formula as the earlier sections. nfcorpus 323 judged queries, scifact
300.

### Headline, plain BM25

| Collection | Lucene Anserini nDCG@10 | Ours nDCG@10 (0.9/0.4) | Ours nDCG@10 (1.2/0.75) | MRR@10 (0.9/0.4) | recall@100 (0.9/0.4) |
| --- | --- | --- | --- | --- | --- |
| nfcorpus | **0.3218** | 0.2931 | 0.2967 | 0.5004 | 0.2245 |
| scifact | **0.6789** | 0.6457 | 0.6457 | 0.6105 | 0.8626 |

Both parameter sets:

| Collection | k1 / b | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| nfcorpus | 0.9 / 0.4 | 0.2931 | 0.5004 | 0.2245 |
| nfcorpus | 1.2 / 0.75 | 0.2967 | 0.5041 | 0.2255 |
| scifact | 0.9 / 0.4 | 0.6457 | 0.6105 | 0.8626 |
| scifact | 1.2 / 0.75 | 0.6457 | 0.6096 | 0.8626 |

### Analysis ablation

8 runs at k1=0.9 b=0.4 with `beir_eval --analysis none|stop|porter|stop+porter`:

| Collection | Analysis | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| nfcorpus | none | 0.2931 | 0.5004 | 0.2245 |
| nfcorpus | stop | 0.2950 | 0.4997 | 0.2249 |
| nfcorpus | porter | **0.3096** | **0.5103** | **0.2356** |
| nfcorpus | stop+porter | 0.3095 | 0.5082 | 0.2355 |
| scifact | none | 0.6457 | 0.6105 | 0.8626 |
| scifact | stop | 0.6462 | 0.6102 | 0.8626 |
| scifact | porter | **0.6715** | **0.6356** | 0.8969 |
| scifact | stop+porter | 0.6695 | 0.6337 | **0.8976** |

Unrounded nDCG@10: nfcorpus porter 0.309565, stop+porter 0.309480; scifact
porter 0.671496, stop+porter 0.669457. Porter leads nDCG@10 and MRR@10 on both
collections; `stop+porter` keeps the scifact recall@100 edge by 0.0007.

Remaining gap with the best config (porter, at Lucene's 0.9/0.4 parameters):

| Collection | Lucene | Ours (porter) | Delta | Relative | Gap before | Share closed |
| --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | 0.3218 | 0.3096 | -0.0122 | -3.8% | -0.0294 | 59% |
| scifact | 0.6789 | 0.6715 | -0.0074 | -1.1% | -0.0360 | 79% |

Porter at 1.2/0.75 scores 0.3090 (nfcorpus) and 0.6751 (scifact); the nfcorpus
and scifact Lucene runs are at 0.9/0.4, so the 1.2/0.75 row is not a matched
comparison and is not used for the gap.

### Paired comparison

Paired bootstrap over judged queries, 10,000 resamples, seed 42, with a
sign-flip permutation p-value; A is ours (porter, 0.9/0.4), B is Lucene.

| Collection | Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | nDCG@10 | 0.3096 [0.277, 0.344] | 0.3218 [0.288, 0.357] | -0.0122 [-0.023, -0.003] (p=0.0042) | 0.0103 | -0.13 |
| nfcorpus | MRR@10 | 0.5103 [0.462, 0.559] | 0.5238 [0.476, 0.572] | -0.0135 [-0.030, 0.003] (p=0.106) | 0.117 | -0.09 |
| nfcorpus | recall@100 | 0.2356 [0.208, 0.264] | 0.2457 [0.218, 0.275] | -0.0101 [-0.021, -0.001] (p=0.0252) | 0.0409 | -0.11 |
| scifact | nDCG@10 | 0.6715 [0.626, 0.715] | 0.6789 [0.634, 0.721] | -0.0074 [-0.023, 0.007] (p=0.329) | 0.338 | -0.06 |
| scifact | MRR@10 | 0.6356 [0.586, 0.683] | 0.6457 [0.598, 0.692] | -0.0101 [-0.028, 0.008] (p=0.261) | 0.277 | -0.06 |
| scifact | recall@100 | 0.8969 [0.862, 0.929] | 0.9253 [0.895, 0.954] | -0.0284 [-0.049, -0.009] (p=0.0022) | 0.0049 | -0.16 |

Multiplicity over the six tests (Holm-Bonferroni / Benjamini-Hochberg, same
row order):

| Collection | Metric | p | Holm | BH |
| --- | --- | --- | --- | --- |
| nfcorpus | nDCG@10 | 0.0103 | 0.0515 | 0.0309 |
| nfcorpus | MRR@10 | 0.117 | 0.351 | 0.176 |
| nfcorpus | recall@100 | 0.0409 | 0.164 | 0.0818 |
| scifact | nDCG@10 | 0.338 | 0.554 | 0.338 |
| scifact | MRR@10 | 0.277 | 0.554 | 0.332 |
| scifact | recall@100 | 0.0049 | 0.0294 | 0.0294 |

Only scifact recall@100 survives Holm at 0.05; BH additionally keeps the
nfcorpus nDCG@10 gap (0.0309). The nfcorpus nDCG@10 difference is now just
past the Holm line, so the earlier "the nfcorpus nDCG@10 lead is real but
small" sentence must not be repeated without the corrected p: quote
"p_permutation 0.0103, Holm 0.0515" and say it does not survive correction.

### Artifacts

| Artifact | Bytes | Lines |
| --- | ---: | ---: |
| `target/bench/runs/nfcorpus-porter-k0.9-b0.4.run` | 66,452,779 | 1,643,103 |
| `target/bench/runs/scifact-porter-k0.9-b0.4.run` | 37,328,553 | 1,104,905 |

Runs are build artifacts and are not committed.

