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
| nDCG@10, nfcorpus, ours (plain BM25, Porter) | 0.3091 | docs/benchmarks/ours-vs-lucene.md |
| nDCG@10, nfcorpus, Lucene BM25 | 0.3218 | docs/benchmarks/lucene-baseline.md |
| nDCG@10, scifact, ours (plain BM25, Porter) | 0.6701 | docs/benchmarks/ours-vs-lucene.md |
| nDCG@10, scifact, Lucene BM25 | 0.6789 | docs/benchmarks/lucene-baseline.md |
| Reranker CV, scifact | +0.0339 ± 0.0266 (t = 2.85) | docs/logs/CP19-v2.md |
| Reranker CV, nfcorpus | no gain | docs/logs/CP19-v2.md |
| Reranker transfer, nfcorpus to scifact | -0.0979 (negative) | docs/logs/CP19-v2.md |
| nDCG@10, nfcorpus, ours - Lucene (paired 95% CI) | -0.0126 [-0.024, -0.003], p=0.0026 | docs/benchmarks/ours-vs-lucene.md |
| MRR@10, nfcorpus, ours - Lucene (paired 95% CI) | -0.0140 [-0.031, 0.002], p=0.09 (not significant) | docs/benchmarks/ours-vs-lucene.md |
| nDCG@10, scifact, ours - Lucene (paired 95% CI) | -0.0088 [-0.023, 0.005], p=0.23 (not significant) | docs/benchmarks/ours-vs-lucene.md |
| recall@100, scifact, ours - Lucene (paired 95% CI) | -0.0284 [-0.049, -0.009], p=0.0022 | docs/benchmarks/ours-vs-lucene.md |

Every retrieval number in this file is a mean over judged queries, and a
comparison must carry a query-level interval and a paired test. The tooling is
`python/eval/significance.py`, driven by
`python -m eval.cli --run A --baseline B --qrels Q --metrics ndcg@10 --significance`:
paired bootstrap over queries, a sign-flip permutation test, and
Holm-Bonferroni / Benjamini-Hochberg correction for multiple comparisons. The
first measured intervals are in "Confidence intervals and paired tests" in
[ours-vs-lucene.md](ours-vs-lucene.md#confidence-intervals-and-paired-tests-wave-1-item-g2).
A gap without an interval is not a result.

## Index and corpus

| Metric | Value | Source |
|---|---|---|
| Trials in the working index | 9,000 (API sample, snapshot 2026-12-06) | docs/logs/CP3.md |
| Index size with positions | 21.2 MB | docs/logs/CP7.md |
| Index size without positions | 17.4 MB | docs/logs/CP7.md |
| Positions cost | +21.3% | docs/logs/CP7.md |
| Posting compression, VByte | 2.218 bytes/posting | docs/logs/CP6-compression.md |
| Posting compression, BitPacked | 1.731 bytes/posting | docs/logs/CP6-compression.md |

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
| nDCG@10, CT 2021, ours (k1=1.2 b=0.75, Porter) | 0.3342 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours (k1=0.9 b=0.4, Porter) | 0.2765 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, Lucene BM25 (0.9/0.4, Anserini default) | 0.2928 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, Lucene BM25 (1.2/0.75) | 0.3644 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours - Lucene, matched 0.9/0.4 (paired 95% CI) | -0.0164 [-0.043, 0.010], p=0.222 (not significant) | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours - Lucene, matched 1.2/0.75 (paired 95% CI) | -0.0302 [-0.058, -0.004], p=0.0236 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, ours - Lucene, mismatched tunings (1.2/0.75 vs 0.9/0.4) | +0.0413 [+0.012, 0.071], p=0.0093 (parameter effect, not an engine effect) | docs/benchmarks/trec-collections.md |
| nDCG@100, CT 2021, ours - Lucene, matched 1.2/0.75 (paired 95% CI) | -0.0131 [-0.022, -0.004], p=0.005 | docs/benchmarks/trec-collections.md |
| MRR@10, CT 2021, ours - Lucene, matched 1.2/0.75 (paired 95% CI) | -0.0065 [-0.067, 0.052], p=0.832 (not significant) | docs/benchmarks/trec-collections.md |
| recall@100, CT 2021, ours - Lucene, matched 1.2/0.75 (paired 95% CI) | -0.0070 [-0.017, 0.002], p=0.137 (not significant) | docs/benchmarks/trec-collections.md |
| Lucene index, CT 2021 (375,580 docs, no positions/raw) | 104,455,707 bytes, 95 s build, 2 threads | docs/benchmarks/trec-collections.md |
| recall@100 ceiling from CT 2021 judging | 0.6965 (mean relevant 154.5 per query) | docs/benchmarks/trec-collections.md |

The 0.3342 number is **not** a win over Lucene BM25. At matched k1/b Lucene is
ahead on nDCG@10 by 0.0164 (0.9/0.4) and 0.0302 (1.2/0.75); the 0.0413 gain in
the mismatched table is what `b = 0.75` is worth on this collection, and it is
worth more to Lucene (+0.0715) than to us (+0.0577).
