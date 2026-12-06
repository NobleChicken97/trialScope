# About browsPriv

browsPriv (working name; formerly TrialScope) is a from-scratch search and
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

Measured 2026-12-06 in WSL2 Ubuntu on Windows. TBD means not measured yet.

| What | Measured |
|---|---|
| Corpus | 9,000 ClinicalTrials.gov studies (v2 API sample), snapshot 2026-12-06 |
| Judged collections | BEIR nfcorpus (3,633 docs, 323 judged queries), scifact (5,183 docs, 300) |
| Lucene baseline (Anserini 2.4.0, BM25 k1=0.9 b=0.4) | nDCG@10 0.3218 nfcorpus / 0.6789 scifact |
| Ours (BM25, Porter) | nDCG@10 0.3091 / 0.6701 |
| Reranker (5-fold topic CV) | +0.0032 +/- 0.0053 nfcorpus (within noise) / +0.0166 +/- 0.0143 scifact |
| Warm search | 0.5-0.65 ms per query (curl time_total, loopback, k=10) |
| Server memory | ~122-188 MB RSS |
| Index size | 21.2 MB with positions / 17.4 MB without (+21.3%) |
| Eligibility parser | 133,879 criteria from 8,984 trials; 39.8% unstructured; F1 TBD |

Full tables and caveats: docs/benchmarks/ours-vs-lucene.md and
docs/benchmarks/lucene-baseline.md.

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

- Unblock the full-registry snapshot (compact the WSL/Docker virtual disks) and
  re-measure at registry scale.
- Obtain the TREC Clinical Trials collections to evaluate matching on official
  judgments.
- Finish the eligibility evaluation: hand-labeled criteria, criterion-type F1,
  slot precision and recall, negation accuracy, and the exclusion tradeoff
  curve.
- Tune per-field BM25F weights and measure pre- versus post-filter integration.
- Measure cross-collection transfer for the reranker.
- Publish the accessibility audit and the demo video (staging is deployed).
