# Limitations

An honest list of what TrialScope does not cover or has not measured. Every
number is measured in this repository (2026-12-06, WSL2 Ubuntu) or marked TBD.
The safety and privacy policy is in docs/safety.md.

## Corpus

- **9,000 studies, not the full registry.** The pinned corpus is a v2 API
  sample (data/raw/sample-10000.jsonl, snapshot 2026-12-06). The full bulk
  snapshot is blocked by the 16GB storage ledger (the WSL2 and Docker virtual
  disks take most of it), so nothing here is measured at registry scale.
- The sample is an API prefix, not a random or stratified sample, so its
  status, phase and condition mix is whatever the API paged out first.
- English only, and ClinicalTrials.gov only: no other registries, no PubMed.
- Registry coverage is uneven: trial records under-represent some populations
  and conditions and skew toward the US and Europe. Results inherit that skew;
  no fairness property is claimed.

## Evaluation

- **TREC Clinical Trials collections: obtainable, not yet evaluated.** The
  previous note said access was not obtained. That was wrong: ir_datasets
  hosts the collections with qrels -
  `clinicaltrials/2021/trec-ct-2021`, `clinicaltrials/2021/trec-ct-2022`,
  `clinicaltrials/2019/trec-pm-2019`, `clinicaltrials/2017/trec-pm-2018` and
  `clinicaltrials/2017/trec-pm-2017` (verified at
  https://ir-datasets.com/clinicaltrials.html). The trec-pm sets are
  patient-to-trial matching with eligibility judgments, which is exactly the
  missing evidence for eligibility matching. Status: acquisition is planned;
  until it lands, matching is still evaluated only on self-labeled data.
- BEIR coverage is partial: only nfcorpus and scifact are on disk; trec-covid
  was not fetched.
- The Lucene baseline is Anserini 2.4.0 directly, not Pyserini (a documented
  deviation, docs/benchmarks/lucene-baseline.md).
- Analysis still differs from Lucene's DefaultEnglishAnalyzer (compound
  splitting, stopword list, length normalization). With Porter, the remaining
  gap is -3.9% on nfcorpus and -1.3% on scifact.
- **The reranker's nfcorpus gain is within noise:** +0.0032 CV nDCG@10 against
  a paired-delta std of 0.0053. The scifact gain (+0.0166) is consistent. The
  model is trained on both collections at once; cross-collection transfer is
  not measured.

## Eligibility engine

- **The v1 parser leaves 39.8% of criteria unstructured** (53,281 of 133,879):
  kind "other" with no extracted slots, so they cannot be checked
  automatically.
- Criterion-type F1 and slot F1 on hand-labeled data are TBD; the v1 parser is
  a rule-based baseline.
- Unknown criteria never exclude a trial, so verdicts are conservative:
  "possibly eligible" often means "many unknowns", not "likely".

## Index and serving

- **Positions are stored only for some fields** (brief title, official title,
  summary, eligibility text; PRD D7). Phrase queries cannot prove adjacency in
  the other fields. Positions cost +21.3% index size (21.2 MB vs 17.4 MB).
- The server scores BM25F with per-field weights (configurable via ranking.json
  or BROWS_PRIV_FIELD_WEIGHTS; defaults title 2.0, eligibility 1.5, others 1.0)
  and per-field length normalization.
- Latency: warm single queries took 0.50-0.65 ms (curl time_total over
  loopback, k=10). p50/p95 under concurrent open-loop load are TBD.
- Memory: server RSS was ~122-188 MB on the 9,000-study sample; behavior on a
  full registry index is TBD.

## Benchmarks

- Every number is "WSL2 on Windows" on the development laptop (PRD 4.1: Intel
  i5-10300H, 16GB RAM). WSL2 is virtualized with its own page-cache behavior; a
  repeat on the Linux deployment instance has not been done.
- Index size as a percentage of raw text and monthly cost are TBD.

## Product

- Not a medical device and not medical advice; no regulatory compliance is
  claimed. The official registry entry and a clinician are the authority.
- The public deployment is live on AWS staging (CloudFront + one t3.micro,
  docs/logs/CP12.md); the accessibility audit and the demo video are TBD.
