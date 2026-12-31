# Measured numbers (authoritative summary)

Every headline number the README quotes appears here with its source. When a
measurement is redone, update this file and the README together; the
`scripts/claims_check.py` check fails if the README quotes a number that appears
in no document under `docs/logs/` or `docs/benchmarks/`.

All measurements on the development machine: WSL2 Ubuntu on Windows, Intel
i5-10300H (4C/8T), 16GB host RAM, unless stated otherwise.

## Retrieval quality

| Metric | Value | Source |
|---|---|---|
| nDCG@10, nfcorpus, ours (plain BM25, Porter) | 0.3096 | docs/benchmarks/ours-vs-lucene.md |
| nDCG@10, nfcorpus, Lucene BM25 | 0.3218 | docs/benchmarks/lucene-baseline.md |
| nDCG@10, scifact, ours (plain BM25, Porter) | 0.6715 | docs/benchmarks/ours-vs-lucene.md |
| nDCG@10, scifact, Lucene BM25 | 0.6789 | docs/benchmarks/lucene-baseline.md |
| Reranker CV, scifact | +0.0339 ± 0.0266 (t = 2.85) | docs/logs/CP19-v2.md |
| Reranker CV, nfcorpus | no gain | docs/logs/CP19-v2.md |
| Reranker transfer, nfcorpus to scifact | -0.0979 (negative) | docs/logs/CP19-v2.md |
| nDCG@10, nfcorpus, ours - Lucene (paired 95% CI) | -0.0122 [-0.023, -0.003], p=0.0103 (Holm 0.0515: not significant after correction) | docs/benchmarks/ours-vs-lucene.md |
| MRR@10, nfcorpus, ours - Lucene (paired 95% CI) | -0.0135 [-0.030, 0.003], p=0.117 (not significant) | docs/benchmarks/ours-vs-lucene.md |
| nDCG@10, scifact, ours - Lucene (paired 95% CI) | -0.0074 [-0.023, 0.007], p=0.338 (not significant) | docs/benchmarks/ours-vs-lucene.md |
| recall@100, scifact, ours - Lucene (paired 95% CI) | -0.0284 [-0.049, -0.009], p=0.0049 | docs/benchmarks/ours-vs-lucene.md |

Every retrieval number in this file is a mean over judged queries, and a
comparison must carry a query-level interval and a paired test. The
nfcorpus/scifact rows are the post-analyzer-unification baseline (one engine
tokenizer for the index and the queries, repeated query terms scored once);
the pre-fix values and the full ablation are kept under "Post-analyzer
unification re-baseline" in [ours-vs-lucene.md](ours-vs-lucene.md). The tooling is
`python/eval/significance.py`, driven by
`python -m eval.cli --run A --baseline B --qrels Q --metrics ndcg@10 --significance`:
paired bootstrap over queries, a sign-flip permutation test, and
Holm-Bonferroni / Benjamini-Hochberg correction for multiple comparisons. The
first measured intervals are in "Confidence intervals and paired tests" in
[ours-vs-lucene.md](ours-vs-lucene.md#confidence-intervals-and-paired-tests-wave-1-item-g2).
A gap without an interval is not a result.

The reranker rows (CP19-v2) were measured on `beir_eval` runs produced before
the 2026-12-09 duplicate-term change, so their candidate pools differ from
what the current evaluator produces. They are not re-measured here; re-run the
CP19 pipeline before quoting them against the new BM25 baseline
([CP-PARITY](../logs/CP-PARITY.md) lists this as a follow-up).

## Index and corpus

| Metric | Value | Source |
|---|---|---|
| Trials in the working index | 9,000 (API sample, snapshot 2026-12-06) | docs/logs/CP3.md |
| Index size with positions | 24.3 MB (analyzer-unified; 21.2 MB with the splitter) | docs/logs/CP-PARITY.md |
| Index size without positions | 20.7 MB (17.4 MB with the splitter) | docs/logs/CP-PARITY.md |
| Positions cost | +17.4% (was +21.3%) | docs/logs/CP-PARITY.md |
| Posting compression, VByte | 2.218 bytes/posting | docs/logs/CP6-compression.md |
| Posting compression, BitPacked | 1.731 bytes/posting | docs/logs/CP6-compression.md |
| CI fixture index (2,059 docs, one segment) | 6,895,945 bytes | docs/logs/CP-PARITY.md |
| Serving index documents (full build, 2026-12-10) | 615,622 (25 segments, 8,548,065 terms, 194,773,001 postings, 1,151.1 MiB) | `data/indexes/full/index.manifest.txt` |

The registry snapshot contains 615,411 studies; the full-serving index was
rebuilt on 2026-12-10 with 615,622 documents. Latency and memory measured on
that build belong to 615,622; the README names both so the two counts are not
conflated.

## Latency

| Metric | Value | Source |
|---|---|---|
| Single query p50 across queries | 0.3-4.1 ms | docs/logs/CP8.md |
| Single query p95, worst query | 8.0 ms (measured 7.98) | docs/logs/CP8.md |
| Open-loop cached p95 at 100 rps | 0.58 ms | docs/benchmarks/loadtest.md |
| Cache-cold p95 at 10 rps, after optimisation | 25.50 ms (was 118.75) | docs/benchmarks/loadtest.md |

## Memory

| Metric | Value | Source |
|---|---|---|
| Server RSS at 9,000 trials | 102 MB | docs/logs/CP23-registry-scale.md |
| Server RSS at 100,000 trials | 469 MB (was 1,381) | docs/logs/CP23-registry-scale.md |
| Full-registry extrapolation | ~2.8 GB linear, ~1.45 GB power fit | docs/logs/CP23-registry-scale.md |

## Eligibility parser (LLM-proxy labels unless stated)

| Metric | Value | Source |
|---|---|---|
| Criterion-type macro F1, annotator A | 0.778 | docs/logs/CP14-16-parser-v2.md |
| Criterion-type macro F1, annotator B | 0.789 | docs/logs/CP14-16-parser-v2.md |
| Negation accuracy | 96.0-96.4% | docs/logs/CP14-16-parser-v2.md |
| Condition slot recall | 0.49 | docs/logs/CP14-16-parser-v2.md |
| Calibration ECE | 0.013-0.022 | docs/logs/CP14-16-parser-v2.md |

## Eligibility matching on official judgments (TREC-PM 2019)

Measured through the real `POST /api/v1/match` endpoint over 12,994 judged
patient-trial pairs. Full method and both measurements:
docs/benchmarks/eligibility-trec-pm.md.

| Metric | Before fixes (parser 2.0.0) | After fixes (parser 2.1.0) |
|---|---|---|
| F1, eligible vs not-eligible | 0.074 (trivial always-eligible baseline 0.072) | 0.0755 (same baseline) |
| F1, eligible vs explicitly excluded | 0.342 | 0.365 |
| False-exclusion rate (eligible predicted ineligible) | 21.9% | 0.4% (2 of 485) |
| Recall on eligible | 0.781 | 0.996 |
| Predicted ineligible (coverage of an exclusion) | 25.0% of pairs | 5.3% of pairs (685) |
| Grade-1 recall (explicit exclusions found) | 20.3% | 5.5% |
| Exclusion precision against not-eligible (0+1) | 96.7% | 99.7% |
| Eligible share in `likely_eligible` / `possibly` / `likely_ineligible` | 4.3% / 3.9% / 3.3% (base rate 3.7%) | 4.3% / 3.9% / 0.3% (base rate 3.7%) |
| Safety-gate suppressed exclusions | n/a | 1,023 pairs |
| Ranking ability (nDCG@10) | not measured at the time | **0.130 vs 0.131 for a random ordering** - the verdict does not rank |
| Disease+gene string ranker, same data | not measured | nDCG@10 **0.384**, P@10 0.152 (vs 0.130 / 0.050), +0.269 [+0.20, +0.34], wins 34/38 queries |

**Grade-semantics correction (2026-12-11).** TREC-PM grades are Definitely
Relevant (2) and Partially Relevant (1), not eligible/excluded, per the track
overview section 5.2. The false-exclusion figures above therefore measure
relevance misses, not medical exclusions, and this collection cannot validate
an eligibility decision at all. See docs/research/ELIGIBILITY-RANKING.md.

Interpretation: the diagnosed causes (over-broad condition slots, `non-` token
splitting, age bounds read from non-age text, generic negated slots, missing
biomarker field) are fixed, and the false-exclusion rate fell 53x. F1 did **not**
materially improve (0.074 to 0.0755 against a 0.072 trivial baseline) because
precision is still dominated by the 10,809 grade-0 pairs. The verdict is now a
safe exclusion filter, not a ranker. Grade-1 recall fell from 20.3% to 5.5%:
that is the measured price of the safety gate. The next F1 step is the
disease/biomarker gate or the LLM adjudicator, not another threshold.

### Disease+gene relevance ranker (2026-12-11)

The step above is now built: `crates/eligibility/src/relevance.rs` scores
disease specificity, gene/variant and demographics, the match endpoint returns a
`relevance` block and orders each verdict group by it (`rank_by`, default
`relevance`), and `on_target` is the score's binary decision at 0.45. Same
harness, same 12,994 judged pairs, 38 queries, 485 Definitely Relevant.

| Metric | Before (verdict order / verdict decision) | After (relevance) |
|---|---|---|
| nDCG@10, API order | 0.1890 | **0.2317** (+0.0427 [+0.0132, +0.0710], 19/4/15 queries) |
| P@10, API order | 0.0816 | **0.1132** (+0.0316 [+0.0079, +0.0579], 8/1/29) |
| nDCG@10 / P@10, relevance score alone | - | **0.5221 / 0.2842** (random 0.1327 / 0.0437) |
| F1, DR vs the rest | 0.0755 | **0.1710** (+0.0990 [+0.0493, +0.1586], 26/2/10) |
| False-exclusion (DR predicted not-on-target) | 0.41% (2/485) | **4.54% (22/485)** |

The court bar (F1 >= 0.15 with false-exclusion <= 5%) is **met** at the declared
cut: 0.1710 and 4.54%. It is met with a thin margin - the F1 bootstrap interval
over queries is 0.0864–0.2691, and a leave-one-query-out threshold lands at
0.475–0.5 with an out-of-fold 5.2% false-exclusion rate. The verdict stays as the
exclusion filter and explanation; adding it to the on-target decision puts the
false-exclusion rate on the 5% boundary (5.0%). Full method and caveats:
docs/benchmarks/eligibility-trec-pm.md.

## Full registry at scale (measured 2026-12-09)

Streamed from the v2 API directly into the store (no raw JSONL on disk), then
built and served. Full detail: docs/logs/CP-SCALE.md.

| Measure | 9k | 100k | 615k (full) |
|---|---|---|---|
| Store | 12.9 MiB | 144.2 MiB | 888.3 MiB |
| Index | 23.1 MiB | 243.9 MiB | 1501.9 MiB |
| Build time | 9.06 s | 59.41 s | 396.92 s |
| Build peak RSS | 196.4 MiB | 219.4 MiB | 260.8 MiB |
| Server idle RSS | 123.5 MiB | 505.2 MiB | 2.06 GiB |
| Server RSS after 10 queries | 277.7 MiB | 715.0 MiB | 2.28 GiB |
| Cold p50 / p95 | 3.99 / 18.45 ms | 15.06 / 78.24 ms | 583 / 2876 ms |

Segment density: 98 segments at the old 2 M posting budget, 25 at 8 M. The
25-segment build cut cold p50 from 746 ms to 139 ms and the index from 1.5 GiB
to 1.15 GiB, which is why 8 M is now the builder default.

Verdict (2026-12-09): indexing scales; serving did not yet at that date. The
full registry needs 8 GiB of RAM and served in hundreds of milliseconds with
the pre-Block-Max-WAND server. The serving path was replaced in stages 0-4 of
[docs/logs/CP-SERVING.md](../logs/CP-SERVING.md); the measured state after
stage 4 is below.

### Serving path at 615k (CP-SERVING stage 4, 2026-12-11)

Fresh server per round, one warmup search, then 10 sequential distinct
requests against an empty query cache, k=10, no reranker, planner on,
Block-Max WAND on, segment-parallel retrieval on (25 segments, 8 vCPU).
Percentiles are nearest-rank over the query class; three rounds.

| Metric | Measured |
|---|---|
| Search p50, short queries (5) | 11.2-12.8 ms |
| Search p95, short queries (5) | 14.6-24.0 ms (median 18.5) |
| Search p50, long natural-language queries (3) | 51.7-53.9 ms |
| Search p95, long natural-language queries (3) | 95.1-120.2 ms (median 100.1) |
| Search p50, all eight search requests (warm, median of three rounds) | 13.7 ms |
| Stage 3 long p95, same protocol | 324.4 ms (median of three rounds) |
| docs_scored, long queries, p95 round | 234,489-235,704 documents |
| Server RSS, idle / after 10 queries / peak | 2.02 GiB / 2.17 GiB / 2.22 GiB |
| 40 ms search-latency target | met for short queries; not met for long natural-language queries |
| 150 ms search-latency interim target (long queries) | met (95.1-120.2 ms p95) |

The 40 ms gate is not claimed for the long class: the honest number is the
95.1-120.2 ms p95 above. Segment-parallel top-k with a shared threshold seed is
the whole gain; tighter per-block bounds were measured and reverted (they cut
documents scored 8-25% without cutting wall time). Full detail and the
reverted experiments: [CP-SERVING](../logs/CP-SERVING.md) section 9.


## Test suites (snapshot; these change every commit)

Use `cargo test --workspace`, `pytest python/tests` and `npm test` for the
current counts. They are deliberately not in the README headline table because
they move too often to be a claims-checked number.

| Suite | Count at v1.1 | Source |
|---|---|---|
| Rust | 323 (plus the ignored 100k differential) | docs/logs/CP-TEST.md |
| Python | 352 | docs/logs/CP-TEST-PY-WEB.md |
| Web | 139 | docs/logs/CP18.md |

## TREC Clinical Trials 2021

BEIR-layout TREC CT 2021: 375,580 documents, 75 judged queries, 35,832
judgments. Anserini 2.4.0 Lucene BM25 against our BM25, all 75 queries,
top-1000 runs. Setup, per-metric paired tables and caveats:
[trec-collections.md](trec-collections.md).

| Metric | Value | Source |
|---|---|---|
| nDCG@10, CT 2021, ours shipped (1.2/0.75, deduped) | 0.4349 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours per-occurrence (1.2/0.75) | 0.3342 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours shipped (0.9/0.4, deduped) | 0.3652 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours per-occurrence (0.9/0.4) | 0.2765 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, Lucene BM25 (0.9/0.4, Anserini default) | 0.2928 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, Lucene BM25 (1.2/0.75) | 0.3644 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours shipped - Lucene, matched 0.9/0.4 (paired 95% CI) | +0.0723 [+0.035, +0.110], p<0.001 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI) | +0.0706 [+0.027, +0.115], p=0.0024 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours per-occurrence - Lucene, matched 0.9/0.4 (paired 95% CI) | -0.0164 [-0.043, 0.010], p=0.222 (not significant) | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours per-occurrence - Lucene, matched 1.2/0.75 (paired 95% CI) | -0.0302 [-0.058, -0.004], p=0.0236 | docs/benchmarks/trec-collections.md |
| nDCG@100, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI) | +0.0459 [+0.021, +0.073], p<0.001 | docs/benchmarks/trec-collections.md |
| MRR@10, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI) | +0.1110 [+0.025, +0.200], p=0.0163 | docs/benchmarks/trec-collections.md |
| recall@100, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI) | +0.0317 [+0.011, +0.053], p=0.0055 | docs/benchmarks/trec-collections.md |
| Lucene index, CT 2021 (375,580 docs, no positions/raw) | 104,455,707 bytes, 95 s build, 2 threads | docs/benchmarks/trec-collections.md |
| recall@100 ceiling from CT 2021 judging | 0.6965 (mean relevant 154.5 per query) | docs/benchmarks/trec-collections.md |

"Shipped" scores a repeated query term once, as the server does; "per-occurrence"
weights query-term frequency the way Lucene's `BoostQuery(term, count)` does.
Both are 2026-12-09 runs with the same tokenizer; the analyzer unification
changes no offline number and the duplicate-term policy is the whole
difference.

The shipped 0.4349 (and 0.3652 at 0.9/0.4) is a measured win over Lucene at
matched k1/b, but it is the **duplicate-term policy**, not a better BM25
formula: at Lucene's own query weighting our engine is still 0.0164 (0.9/0.4)
and 0.0302 (1.2/0.75) behind on nDCG@10. Any headline that quotes 0.4349
without that sentence overclaims the engine.

## Typo tolerance (D4, measured 2026-12-31)

Server-side zero-result "did you mean" correction (index vocabulary, edit
distance 1 for tokens up to 6 characters, 2 for longer, min doc_freq 2, at
most 3 fixes, negations/phrases/field filters untouched; results are never
rewritten). Measured on the judged fixtures with `beir_eval --spell` and
`scripts/make_typo_queries.py --seed 42` (one seeded edit per query):

| Fixture | Queries (typoed) | Clean nDCG@10 | Typo nDCG@10 | Typo + spell nDCG@10 | Queries with no hits clean/typo/spell | Corrected queries | Top-1 accuracy |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | 69 (49) | 0.3532 | 0.2435 | 0.3019 | 10 / 27 / 14 | 41 | 27/37 (0.73) |
| scifact | 50 (50) | 0.9226 | 0.8775 | 0.9152 | 0 / 0 / 0 | 35 | 28/35 (0.80) |

Clean runs with and without the `--spell` build are byte-identical (no
regression on clean queries). The offline tool corrects in analysed
(stemmed) term space; the server corrects raw tokens against the live index
vocabulary. Top-1 accuracy excludes four nfcorpus queries the injector left
unchanged. v1 corrects only zero-result queries; a multi-term query with one
typo that still returns results is deliberately not corrected. Reproduce:

```sh
cargo build --release -p browspriv-tools --bin beir_eval
.venv/bin/python scripts/make_typo_queries.py --queries fixtures/judged/nfcorpus/queries.jsonl \
  --corpus fixtures/judged/nfcorpus/corpus.jsonl --out /tmp/nfcorpus_typo.jsonl --seed 42
./target/release/beir_eval --corpus fixtures/judged/nfcorpus/corpus.jsonl \
  --queries /tmp/nfcorpus_typo.jsonl --out /tmp/nfcorpus_typo.run \
  --k1 0.9 --b 0.4 --hits 1000 --analysis porter --spell
PYTHONPATH=python .venv/bin/python -m eval.cli --run /tmp/nfcorpus_typo.run \
  --qrels fixtures/judged/nfcorpus/qrels.tsv --qrels-format beir --metrics ndcg@10
```

## Hosting

Hosting was paused on 2026-12-28 when cloud credits expired; monthly cost of
the next deployment target is not priced (TBD). See
docs/logs/SESSION-2026-12-28.md.
