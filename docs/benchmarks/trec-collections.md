# TREC Clinical Trials 2021: Lucene BM25 baseline

Recorded: 2026-12-09. Measured in WSL2 Ubuntu, Java 21.0.13.1, Python 3.12.3.
Lucene baseline: Anserini 2.4.0 BM25 (`data/lucene/anserini-fatjar.jar`).
Ours: `beir_eval` BM25 over `InMemoryIndex` (Porter analysis).
Reproduce with `bash scripts/bench_trec_ct.sh` (index + search) and
`scripts/bench_trec.sh trec-ct-2021` (our side, BEIR conversion).

> **Current numbers:** everything up to "Verdict (pre-fix)" predates the
> 2026-12-09 duplicate-term change in `beir_eval`. The shipped system now
> scores a repeated query term once, as the server always has; the
> re-measured tables and the like-for-like engine comparison are under
> [Post-analyzer-unification re-measurement](#post-analyzer-unification-re-measurement-2026-12-09).

## Headline

**TrialScope's first TREC CT 2021 number, nDCG@10 0.3342, is not a win over
Lucene BM25.** It is a win over a *mistuned* Lucene run. At Lucene's default
parameters ours is 0.0164 behind, and at the parameters that produced 0.3342
it is 0.0302 behind:

| System | k1 / b | nDCG@10 | nDCG@100 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- | --- |
| Lucene BM25 | 0.9 / 0.4 (Anserini default) | **0.2928** | **0.1955** | **0.5820** | **0.1369** |
| Ours | 0.9 / 0.4 | 0.2765 | 0.1905 | 0.5510 | 0.1326 |
| Lucene BM25 | 1.2 / 0.75 | **0.3644** | **0.2530** | **0.6953** | **0.1783** |
| Ours | 1.2 / 0.75 (our default, the 0.3342 run) | 0.3342 | 0.2399 | 0.6888 | 0.1713 |

Lucene wins every metric in both parameter rows. The 0.3342-vs-0.2928 gap
(+0.0413) that the headline number looks like is almost entirely the k1/b
change, and the collection rewards that change more for Lucene (+0.0715) than
for us (+0.0577).

## Collection

BEIR layout in `data/judged/trec/trec-ct-2021/beir/`
(`corpus.jsonl`, `queries.jsonl`, `qrels/test.tsv`).

| Item | Value |
| --- | --- |
| Documents | 375,580 (0 duplicate ids) |
| Queries with qrels | 75 |
| Judgments | 35,832 (24,243 at 0, 6,019 at 1, 5,570 at 2) |
| Judged per query | mean 477.8, min 301, max 616 |
| Relevant (grade >= 1) per query | mean 154.5, min 13, max 351 |
| Mean document length | 501 words (188.1M words total) |
| Mean query length | 135 words (min 51, max 218) |

The queries are long clinical vignettes and the documents are long trial
records, which is why relevance here is unusually sensitive to `b`.

## Setup

Both systems index `title + ". " + text` and answer all 75 queries with a
top-1000 run file.

| Item | Lucene | Ours |
| --- | --- | --- |
| Engine | Anserini 2.4.0 / Lucene | `browspriv-engine` `InMemoryIndex` |
| Analyzer | `DefaultEnglishAnalyzer` (Porter, English stopwords removed) | Porter stemmer, `stopwords: false` (stopwords kept) |
| BM25 | Lucene BM25, k1/b as tabulated | BM25, k1/b as tabulated |
| Positions / docvectors / raw | not stored | n/a (rebuilt per run) |
| Run depth | 1000 | 1000 |

Lucene indexing command (no `-storeRaw`: it exists so rerankers and PRF can
re-read source documents, costs roughly the corpus size, and BM25 scoring needs
none of it):

```bash
java -cp data/lucene/anserini-fatjar.jar io.anserini.index.IndexCollection \
  -collection JsonCollection \
  -input data/lucene/converted/trec-ct-2021/docs \
  -index data/lucene/trec-ct-2021-index \
  -threads 2

java -cp data/lucene/anserini-fatjar.jar io.anserini.search.SearchCollection \
  -index data/lucene/trec-ct-2021-index \
  -topics data/lucene/converted/trec-ct-2021/topics.tsv \
  -topicReader TsvInt \
  -output data/lucene/runs/trec-ct-2021-bm25.run.tsv \
  -bm25 -bm25.k1 0.9 -bm25.b 0.4 -hits 1000 -format trec
```

`bash scripts/bench_trec_ct.sh` runs both stages. The 1.2/0.75 row is the same
search with the parameters overridden:

```bash
K1=1.2 B=0.75 RUN=data/lucene/runs/trec-ct-2021-bm25-k1.2-b0.75.run.tsv \
  bash scripts/bench_trec_ct.sh search
```

Our runs:

```bash
./target/release/beir_eval --corpus .../corpus.jsonl --queries .../queries.jsonl \
  --out target/bench/runs/trec-ct-2021.run --analysis porter --k1 1.2 --b 0.75 --hits 1000
./target/release/beir_eval ... --out target/bench/runs/trec-ct-2021-lucene-params.run \
  --analysis porter --k1 0.9 --b 0.4 --hits 1000
```

Scoring is the same CLI and metrics as ours elsewhere in
`docs/benchmarks/`:

```bash
PYTHONPATH=python .venv/bin/python -m eval.cli \
  --run <run> --qrels data/judged/trec/trec-ct-2021/beir/qrels/test.tsv \
  --metrics ndcg@10,ndcg@100,mrr@10,recall@100
```

## Paired comparisons

Paired bootstrap over the 75 queries, 10,000 resamples, seed 42, with a
sign-flip permutation p-value; A is ours, B is Lucene.

**Matched at Lucene's defaults (0.9 / 0.4):**

| Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] | p permutation |
| --- | --- | --- | --- | --- |
| ndcg@10 | 0.2765 [0.224, 0.330] | 0.2928 [0.242, 0.345] | -0.0164 [-0.043, 0.010] (p=0.222) | 0.24 |
| ndcg@100 | 0.1905 [0.158, 0.223] | 0.1955 [0.165, 0.225] | -0.0050 [-0.015, 0.005] (p=0.32) | 0.331 |
| mrr@10 | 0.5510 [0.461, 0.640] | 0.5820 [0.490, 0.673] | -0.0310 [-0.111, 0.047] (p=0.435) | 0.457 |
| recall@100 | 0.1326 [0.108, 0.159] | 0.1369 [0.113, 0.162] | -0.0043 [-0.012, 0.003] (p=0.248) | 0.261 |

All four intervals contain zero: at Lucene's parameters the two systems are
not distinguishable on 75 queries, and the point estimates are all slightly
against us. Per query, ours is better on 29, Lucene on 36, 10 ties.

**Matched at 1.2 / 0.75 (our shipped configuration):**

| Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] | p permutation |
| --- | --- | --- | --- | --- |
| ndcg@10 | 0.3342 [0.278, 0.392] | 0.3644 [0.308, 0.421] | **-0.0302 [-0.058, -0.004]** (p=0.0236) | 0.0278 |
| ndcg@100 | 0.2399 [0.201, 0.278] | 0.2530 [0.215, 0.290] | **-0.0131 [-0.022, -0.004]** (p=0.005) | 0.0057 |
| mrr@10 | 0.6888 [0.601, 0.774] | 0.6953 [0.609, 0.779] | -0.0065 [-0.067, 0.052] (p=0.832) | 0.834 |
| recall@100 | 0.1713 [0.141, 0.203] | 0.1783 [0.148, 0.210] | -0.0070 [-0.017, 0.002] (p=0.137) | 0.156 |

At our own parameters Lucene is significantly ahead on nDCG@10 and nDCG@100,
level on MRR@10 and recall@100. Per query: ours better on 30, Lucene on 36,
9 ties. Effect sizes (Cohen's d_z): nDCG@10 -0.25, nDCG@100 -0.32.

**The mismatched comparison the 0.3342 headline implies** (ours 1.2/0.75 vs
Lucene 0.9/0.4) is +0.0413 [+0.012, +0.071], p=0.0093, d_z 0.31; ours better
on 45 queries, Lucene on 22, 8 ties. That is a real difference, but it measures
the parameter set, not the engine:

| Parameter effect | Delta nDCG@10 [95% CI] | p |
| --- | --- | --- |
| Lucene 1.2/0.75 - Lucene 0.9/0.4 | +0.0715 [+0.048, +0.096] | <0.001 |
| Ours 1.2/0.75 - ours 0.9/0.4 | +0.0577 [+0.036, +0.080] | <0.001 |

`b = 0.75` is worth more on this collection than the entire engine gap between
the two systems. Any comparison on TREC CT 2021 that does not fix k1/b is
comparing tunings.

## Index size and build time

| Item | Lucene | Ours |
| --- | --- | --- |
| Index size (375,580 docs) | 104,455,707 bytes (99.6 MiB) | not instrumented for this corpus |
| Build time | 95 s wall (`Total 375,580 documents indexed in 00:01:34`), 90 s on a repeat build; 2 threads, 0 errors | 979 s wall for load + index + search in one process |
| Search, 75 queries x top-1000 | 4 s at 0.9/0.4, 16 s at 1.2/0.75 | included in the 979 s |

The two build times are not comparable: 95 s is Lucene indexing alone from a
pre-converted JSONL file, while 979 s is our whole `beir_eval` process
(JSON parse of 1.5 GB, in-memory index build, then the search stage) on a
7.9 GB WSL VM where it peaked at 5.7 GB RSS. The index sizes are also not
comparable: ours was not
measured on this corpus, and the closest measured build is the 9,000-trial
working index at 24.3 MB with positions / 17.4 MB without after the
2026-12-09 analyzer unification (21.2 MB with the splitter; `docs/logs/CP7.md`,
`docs/logs/CP-PARITY.md`). Treat the size row as "Lucene measured, ours
unknown", not as a win.

## Caveats

1. **Single Lucene configuration per row.** Two BM25 settings, otherwise
   Anserini defaults: no BM25+RM3, no fielded/BM25F weighting, no stopword or
   stemmer sweep, no passage retrieval, no dense or hybrid baseline. A tuned
   Lucene run or a published neural baseline on CT 2021 would move the bar
   well above 0.3644. This doc only establishes that plain Lucene BM25 beats
   our plain BM25 at equal parameters.
2. **The analysers differ, and not in our favour on this corpus.** Lucene's
   `DefaultEnglishAnalyzer` stems with Porter and drops English stopwords; ours
   stems with Porter and keeps stopwords. Part of the matched-parameter gap is
   therefore analyser behaviour, not scoring.
3. **The qrels are pooled and sparse relative to the corpus.** 35,832
   judgments over 375,580 documents, ~478 judged per query. Unjudged documents
   that either system retrieves in its top-100 are scored as non-relevant, so
   nDCG@100 and recall@100 are pessimistic in absolute terms for both systems.
   recall@100 also has a hard ceiling from the judging itself: with a mean of
   154.5 relevant documents per query, the mean `min(100, rel)/rel` ceiling is
   0.6965. The absolute recall numbers are not comparable to a densely judged
   collection; the paired deltas are the usable signal.
4. **75 queries.** The intervals cover query sampling only. They do not cover
   the choice of collection, analyser, or parameter grid, and the two
   significant results above would not survive a strict correction across the
   many comparisons in this document (Holm-Bonferroni over the eight
   matched-parameter tests leaves only nDCG@100 at 1.2/0.75 significant).
5. **One run per configuration, no seed variance.** BM25 is deterministic, so
   this is a small caveat, but there is no run-to-run error bar.

## Verdict (pre-fix)

On TREC Clinical Trials 2021, plain Lucene BM25 is the stronger system at equal
k1/b: -0.0164 nDCG@10 at 0.9/0.4 (not significant) and -0.0302 at 1.2/0.75
(significant). Our 0.3342 beats only the 0.9/0.4 Lucene run, by 0.0413, and
that comparison is invalid as an engine comparison because it changes k1/b at
the same time. The honest statement for the README is that TrialScope BM25 is
within about 0.03 nDCG@10 of Lucene BM25 on this collection when both are
tuned, and currently slightly behind.

## Post-analyzer-unification re-measurement (2026-12-09)

Two changes landed on 2026-12-09 (see [CP-PARITY](../logs/CP-PARITY.md)):

1. **One analyzer.** The segment index and the query side now use the engine
   tokenizer. `beir_eval` already did, so this changes no offline number; it
   fixes the fact that the served index ranked different text.
2. **Served duplicate-term policy.** `beir_eval` now scores a query term once
   however often it occurs, the rule `crates/server/src/search.rs::Retriever`
   has always applied. Before, it scored each occurrence.

The second change is large on this collection because the queries are long
clinical vignettes: mean 135.1 analyzed tokens, 93.8 distinct, so **30.5% of
query tokens are repeats**.

### What Lucene does with a repeated term

Anserini's `BagOfWordsQueryGenerator` (2.4.0; `javap -c` on
`data/lucene/anserini-fatjar.jar`) analyzes the query, groups the tokens by
term (`Collectors.groupingBy(identity(), counting())`) and adds one
`TermQuery` per **distinct** term wrapped in `BoostQuery(term, count)`.
Lucene's BM25 multiplies that boost into the term score, so a term repeated
`k` times contributes `k` times its single-term score. That is algebraically
the same weighting as scoring it once per occurrence, which our evaluator did
before the change. So:

- **Engine comparison at equal query weighting** (ours scores each occurrence,
  as Lucene does): still 0.3342 vs 0.3644 at 1.2/0.75, a gap of -0.0302. The
  scorer gap did not close.
- **Shipped configuration** (ours drops qtf, as the server always has):
  **0.4349 vs 0.3644** at 1.2/0.75, **+0.0706**. The product is ahead of
  Lucene's default BM25, and the gain comes from the duplicate-term policy,
  which Lucene applies to itself and we no longer do.

Both are reported, because they answer different questions: "is the BM25
engine better?" and "does the shipped configuration rank better than the
Lucene baseline as configured?".

### Runs

`bash scripts/bench_trec.sh trec-ct-2021` (Porter, k1=1.2 b=0.75) and the same
with `--k1 0.9 --b 0.4`, all 75 queries, top-1000. The per-occurrence rows are
the 2026-12-09 pre-change runs; they reproduce the numbers above exactly, so
the delta is the policy and not the tokenizer.

| System | k1 / b | nDCG@10 | nDCG@100 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- | --- |
| Lucene BM25 | 0.9 / 0.4 | 0.2928 | 0.1955 | 0.5820 | 0.1369 |
| Ours, per-occurrence | 0.9 / 0.4 | 0.2765 | 0.1905 | 0.5510 | 0.1326 |
| Ours, shipped (deduped) | 0.9 / 0.4 | **0.3652** | **0.2278** | **0.7538** | **0.1532** |
| Lucene BM25 | 1.2 / 0.75 | 0.3644 | 0.2530 | 0.6953 | 0.1783 |
| Ours, per-occurrence | 1.2 / 0.75 | 0.3342 | 0.2399 | 0.6888 | 0.1713 |
| Ours, shipped (deduped) | 1.2 / 0.75 | **0.4349** | **0.2990** | **0.8063** | **0.2100** |

### Paired comparisons, shipped configuration

Paired bootstrap over the 75 queries, 10,000 resamples, seed 42, sign-flip
permutation p; A is ours (shipped), B is Lucene at the same k1/b.

Matched at Lucene's defaults (0.9 / 0.4):

| Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- |
| ndcg@10 | 0.3652 [0.315, 0.418] | 0.2928 [0.242, 0.345] | +0.0723 [+0.035, +0.110] (p<0.001) | <0.001 | 0.43 |
| ndcg@100 | 0.2278 [0.199, 0.257] | 0.1955 [0.165, 0.225] | +0.0323 [+0.013, +0.052] (p<0.001) | 0.0018 | 0.38 |
| mrr@10 | 0.7538 [0.674, 0.830] | 0.5820 [0.490, 0.673] | +0.1718 [+0.083, +0.261] (p<0.001) | <0.001 | 0.43 |
| recall@100 | 0.1532 [0.131, 0.178] | 0.1369 [0.113, 0.162] | +0.0162 [+0.001, +0.032] (p=0.0342) | 0.0437 | 0.24 |

Matched at 1.2 / 0.75:

| Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- |
| ndcg@10 | 0.4349 [0.384, 0.489] | 0.3644 [0.308, 0.421] | +0.0706 [+0.027, +0.115] (p=0.0014) | 0.0024 | 0.36 |
| ndcg@100 | 0.2990 [0.267, 0.332] | 0.2530 [0.215, 0.290] | +0.0459 [+0.021, +0.073] (p<0.001) | <0.001 | 0.39 |
| mrr@10 | 0.8063 [0.737, 0.871] | 0.6953 [0.609, 0.779] | +0.1110 [+0.025, +0.200] (p=0.0096) | 0.0163 | 0.28 |
| recall@100 | 0.2100 [0.183, 0.239] | 0.1783 [0.148, 0.210] | +0.0317 [+0.011, +0.053] (p=0.0014) | 0.0055 | 0.33 |

Holm-Bonferroni over the four metrics: all four survive at 1.2/0.75 (largest
adjusted p 0.0163); at 0.9/0.4 the recall@100 permutation p (0.0437) is
exactly the Holm-adjusted value and is marginal, while the other three survive
comfortably.

### Caveats for this section

- The engine-only comparison at equal query weighting is unchanged and still
  negative: -0.0164 (0.9/0.4) and -0.0302 (1.2/0.75) nDCG@10. Do not quote
  the shipped win as a better BM25 formula.
- Lucene's qtf boost is the Anserini default, not a tunable we varied. A
  Lucene run that dropped the boost (one clause per distinct term, no
  `BoostQuery`) would be the like-for-like configuration for the shipped
  policy; that run was not measured.
- The qrels are the same pooled judgments, so any system that retrieves
  unjudged relevant documents is under-scored. This change improves our
  ranking on judged documents; it does not change the pooling bias.
- 75 queries: the intervals cover query sampling only. All of the above is one
  collection and one run per configuration (BM25 is deterministic).

## Verdict (2026-12-09, shipped configuration)

The shipped system now beats the Anserini BM25 baseline on TREC CT 2021 at
both matched parameter sets on nDCG@10, nDCG@100 and MRR@10, with recall@100
significantly ahead at 0.9/0.4 and at 1.2/0.75. The win is the product's
duplicate-term policy, not a stronger BM25 formula: at Lucene's own
query-term-frequency weighting our engine is still 0.016-0.030 behind on
nDCG@10. The README must state both, or it overclaims.

