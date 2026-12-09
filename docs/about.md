# About TrialScope

TrialScope (formerly browsPriv) is a from-scratch search and
eligibility-matching engine over the public ClinicalTrials.gov registry. It
builds its own inverted index, ranks with BM25F-style scoring, parses each
trial's free-text inclusion and exclusion criteria into structured rules, and
matches a described patient profile against them - explaining every ranking
and every criterion. Quality is measured on judged biomedical collections
against Lucene BM25 and published, including where the engine loses.

## Architecture

Registry JSONL (ClinicalTrials.gov v2 API) -> streaming ingest in Python ->
normalized, zstd-compressed document store -> rule-based eligibility parser ->
Rust indexer (immutable segments with checksums and a manifest, attribute
columns, token positions) -> axum query server (BM25F with per-field weights, exact phrase
queries, filters, match endpoint, per-term explanations, snippets, query cache,
rate limiting, metrics) -> React and TypeScript frontend. Offline, the same
engine library is evaluated on BEIR collections next to an Anserini/Lucene
baseline, and a LightGBM reranker is trained in Python and served by a Rust
tree evaluator with parity tests.

## Measured numbers

Measured 2026-12-06 in WSL2 Ubuntu on Windows unless stated. The table follows
docs/benchmarks/summary.md, where every number carries its source.

| What | Measured |
|---|---|
| Corpus | 9,000 ClinicalTrials.gov studies from a 10,000-request v2 API sample, snapshot 2026-12-06; the full registry is 614,857 studies and is not built |
| Judged collections | BEIR nfcorpus (3,633 docs, 323 queries) and scifact (5,183 docs, 300); TREC trec-ct-2021 on disk (75 queries, 35,832 judgments), not yet evaluated |
| Lucene baseline (Anserini 2.4.0, BM25 k1=0.9 b=0.4) | nDCG@10 0.3218 nfcorpus / 0.6789 scifact |
| Ours (plain BM25, Porter) | nDCG@10 0.3091 / 0.6701 |
| Reranker v2 (5-fold topic CV) | nfcorpus no gain (+0.00004 +/- 0.0104) / scifact +0.0339 +/- 0.0266 (paired t=2.85); cross-collection transfer negative both ways (-0.0979 nfcorpus to scifact, -0.0190 scifact to nfcorpus) |
| Warm search | p50 0.3-4.1 ms across queries, p95 max 8.0 ms (single queries, CP8); open-loop cached p95 0.58 ms at 100 rps |
| Server memory | 102 MB RSS at 9k trials, 469 MB at 100k (full-registry extrapolation ~2.8 GB linear, ~1.45 GB power fit) |
| Index size | 21.2 MB with positions / 17.4 MB without (+21.3%) |
| Eligibility parser | 133,879 criteria from 8,984 trials; 11.8% unstructured at parser v2 (39.8% at v1); v2 kind macro F1 0.778/0.789 on LLM-proxy labels (not hand labels); calibrated ECE 0.013-0.022 (in-sample fit) |

Full tables and caveats: docs/benchmarks/ours-vs-lucene.md,
docs/benchmarks/lucene-baseline.md and docs/logs/CP19-v2.md.

## Safety

**Informational and educational project. Not a medical device and not medical
advice.** The official registry entry and the trial contact are authoritative,
and a clinician decides what applies to a person. browsPriv never says someone
is eligible; it says "may be eligible based on the information provided". The
full policy is docs/safety.md.

## Independence

This project is independent and not affiliated with any company or sponsor. It
uses public data and its own code only.

## What I would do next

- Build and serve the full registry. The 40GB cap removed the disk block
  (docs/checkpoints.md); the measured blocker is memory, ~2.8 GB linear or
  ~1.45 GB by power fit at 614,857 studies (docs/logs/CP23-registry-scale.md),
  so the work is the memory budget and index reader (Roadmap 0.2 and 4.1).
- Evaluate retrieval on trec-ct-2021, which is on disk with 75 queries and
  35,832 judgments; fetch the trec-pm collections and build the matching
  harness before claiming patient-to-trial evidence (Roadmap 0.3 and Gate 3).
- Replace the LLM-proxy eligibility numbers with a hand-labelled gold set, then
  measure the false-exclusion tradeoff on judged profiles (Roadmap 1.3, 1.4 and
  3.1-3.4; docs/logs/CP14-16-parser-v2.md).
- Collapse the two ranking implementations: one segment-backed scorer for
  offline and HTTP, with an nDCG check over `/api/v1/search` (Roadmap 0.5.2;
  docs/research/AUDIT.md section 4, item 4).
- Tune BM25F field weights and k1/b, and test hybrid or dense retrieval only
  after the harness reports confidence intervals (Roadmap Waves 1-2).
- Close the remaining credibility-sprint items: gates that do not skip, an
  origin that is not open, and artifacts that can be restored (Roadmap
  0.5.3-0.5.5).
