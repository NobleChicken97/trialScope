# Limitations

An honest list of what TrialScope does not cover or has not measured. This page
was rewritten on 2026-12-09 against `docs/benchmarks/summary.md`; measurements
are from 2026-12-06 and were taken in WSL2 Ubuntu unless stated. TBD means the
number does not exist yet, and the text names what would produce it. The safety
and privacy policy is in `docs/safety.md`.

## Corpus

- **The working corpus is 9,000 studies, not the registry.** The pinned sample
  is `data/raw/sample-10000.jsonl`: 9,000 studies fetched from the
  ClinicalTrials.gov v2 API on 2026-12-06. The fetch requested 10,000 and
  stopped after an API 502, before retry logic was added
  (`data/raw/sample-10000.manifest.json`; `docs/logs/CP3.md`).
- **The sample is sequential API pages, not a random or stratified sample.**
  The fetcher passes no sort or filter and follows `nextPageToken`
  (`scripts/fetch_registry_sample.py`), so the status, phase and condition mix
  in `docs/logs/CP3.md` is whatever that order returned. Results inherit that
  selection; no sampling weights are applied.
- **The full registry is 614,857 studies and has not been built or served.**
  The API reported `totalCount = 614,857` on 2026-12-06, a 6.149x scale factor
  over the measured 100,000-study build (`docs/logs/CP23-registry-scale.md`).
  Disk no longer blocks a full build: the 16GB cap was raised to 40GB (38GB in
  CI) on 2026-12-09 (`docs/checkpoints.md`), and the 100k build used a 144 MiB
  parsed store and a 223 MiB index (`docs/logs/CP23-registry-scale.md`). Memory
  is the remaining blocker: 469 MB at 100k extrapolates to ~2.8 GB linearly,
  ~1.45 GB by power fit, with a ~2 GB floor from resident segment files - above
  the 1 GB instance (`docs/logs/CP23-registry-scale.md`).
- **English analysis and ClinicalTrials.gov only.** Stopwords and stemming are
  English (ADR 003) and the eligibility parser's rules and vocabularies are
  English (`docs/logs/CP14-16-parser-v2.md`). No second registry and no PubMed
  records are ingested (`docs/logs/CP3.md`; PubMed is off by default in
  `docs/PRD.md` D3).
- **Registry coverage is uneven.** Trial records under-represent some
  populations and conditions and skew toward the US and Europe; results inherit
  that skew, and no fairness property is measured or claimed
  (`docs/safety.md`; `docs/PRD.md` section 14). This is a stated policy
  limitation, not a quantity in the benchmark set.

## Evaluation

- **TREC Clinical Trials data is partly on disk, and none of it is evaluated.**
  `trec-ct-2021` is present with documents, queries and qrels (75 queries,
  35,832 judgments). `data/judged/trec/README.md` also catalogues
  `trec-ct-2022` (50 topics, no qrels shipped) and `trec-pm-2019` /
  `trec-pm-2018` / `trec-pm-2017` (40/50/30 queries, 12,996/14,188/13,019
  judgments); those four directories were not in the tree at this pass, so
  fetch them with `python scripts/fetch_trec.py --docs --only <name>`. No TREC
  number exists yet: `scripts/bench_trec.sh trec-ct-2021 --significance` is the
  measurement for retrieval. There is no matching harness for trec-pm yet;
  building one is prerequisite work for Roadmap 0.3 and Gate 3.
- **BEIR coverage is two collections.** Only nfcorpus (3,633 documents, 323
  evaluated queries, 12,334 judgments) and scifact (5,183 documents, 300
  queries, 339 judgments) are on disk; the trec-covid zip is missing
  (`docs/benchmarks/lucene-baseline.md`).
- **The Lucene baseline is Anserini 2.4.0 run directly**, not Pyserini, a
  documented deviation (`docs/benchmarks/lucene-baseline.md`).
- **The retrieval gap to Lucene remains.** With Porter analysis, nDCG@10 is
  3.9% below Lucene on nfcorpus and 1.3% below on scifact; with no analysis the
  gaps are 8.1% and 5.3%. The remaining analyzer differences are compound
  splitting, the stopword list and length normalization
  (`docs/benchmarks/ours-vs-lucene.md`).
- **The headline retrieval numbers are plain BM25, not the served BM25F.**
  `beir_eval` ran without `--bm25f` over title plus text
  (`docs/benchmarks/ours-vs-lucene.md`; `docs/benchmarks/summary.md`). The
  server scores per-field BM25F, and no nDCG on the served HTTP path is
  published: the offline evaluator's reference index cannot read segment files,
  so it rebuilds documents in memory (`docs/logs/CP8b.md`). One 200-trial
  equality test covers the two scorers (`docs/research/AUDIT.md` section 4,
  item 4).
- **The reranker wins on one collection, is neutral on the other, and does not
  transfer.** Five-fold topic cross-validation gives scifact +0.0339 ± 0.0266
  nDCG@10 (paired t = 2.85) and nfcorpus +0.00004 ± 0.0104 (no measurable
  gain). Cross-collection transfer loses to BM25 on the target in both
  directions: nfcorpus to scifact -0.0979, scifact to nfcorpus -0.0190
  (`docs/logs/CP19-v2.md`). The model is trained on both collections; it needs
  in-domain training data. Early stopping uses the held-out fold, so the CV
  numbers are mildly optimistic (same log).

## Eligibility engine

- **The evidence is LLM-proxy, not hand labels.** Both headline passes measure
  agreement with LLM annotators following the protocol; the pre-registered gate
  requires hand labels, which do not exist yet
  (`docs/logs/CP14-16-parser-v2.md`; `docs/checkpoints.md`). Read every parser
  number below that way.
- **11.8% of criteria remain unstructured at parser v2** (rate 0.118 of 133,879
  criteria; v1 was 39.8%, 53,281): kind `other` with no extracted slots, so they
  cannot be checked automatically (`docs/logs/CP14-16-parser-v2.md`;
  `docs/logs/CP14-16.md`).
- **Slot extraction is partial.** Recall is 0.490/0.492 for conditions,
  0.360/0.421 for drugs, 0.571/0.382 for lab checks and 0.750/0.739 for time
  windows; condition precision falls to 0.331/0.267 as the parser names specific
  concepts (`docs/logs/CP14-16-parser-v2.md`). Criterion-type macro F1 is
  0.778/0.789 and negation accuracy 96.0-96.4% on the two LLM passes.
- **Confidence is calibrated in-sample.** ECE is 0.013/0.022 after bucket
  calibration, but the buckets are fitted and scored on the same rows; before
  calibration it was 0.586/0.607. Do not use confidence for routing
  (`docs/logs/CP14-16-parser-v2.md`).
- **There is no matching evaluation on judged data.** No labelled eligibility
  fixture exists, so the false-exclusion gate is a declared target rather than
  a measurement (`docs/adr/017-release-gate-thresholds.md`;
  `docs/ROADMAP.md` items 1.3 and 1.4). Unknown criteria never exclude a trial,
  so "possibly eligible" often means "many unknowns": one 20-trial run returned
  0 likely, 20 possibly (`docs/logs/CP17.md`).

## Index and serving

- **Positions are stored only for four fields** - brief title, official title,
  summary and eligibility text (PRD D7; `crates/indexer/src/fields.rs`). Phrase
  queries cannot prove adjacency in the other fields. Positions cost +21.3%
  index size (21.2 MB vs 17.4 MB) (`docs/logs/CP7.md`).
- **Latency is single-node and mostly cached.** Single queries measured p50
  0.3-4.1 ms and p95 at most 8.0 ms; the open-loop cached path measured p95
  0.58 ms at 100 rps, and the cache-cold path p95 25.50 ms at 10 rps after
  optimisation (was 118.75) (`docs/logs/CP8.md`; `docs/benchmarks/loadtest.md`).
  The 100 rps figure is cached, one run per rate, and the script did not probe
  above 100 rps, so it is a lower bound rather than a ceiling
  (`docs/benchmarks/loadtest.md`). At 100,000 studies the uncached mix measured
  p50 160.3 ms / p95 514.8 ms at 10 rps (`docs/logs/CP23-registry-scale.md`).
- **Memory is measured to 100k studies and extrapolated to the full registry.**
  Server RSS is 102 MB at 9,000 studies and 469 MB at 100,000 (down from
  1,381 MB); the full-registry extrapolations are ~2.8 GB linear and ~1.45 GB
  power fit (`docs/logs/CP23-registry-scale.md`). Full-registry RSS and
  latency remain TBD: building and serving the 614,857-study index is the
  measurement that would produce them (Roadmap 0.2 and 4.1).
- **One node, no high availability.** The deployment is a single t3.micro
  behind CloudFront with no replication or failover (`docs/logs/CP12.md`;
  ADR 016).
- **The public read API has no authentication.** Search, stats and metrics are
  public; only `POST /admin/reload` requires a bearer token, and rate limiting
  is a per-process bucket (`docs/logs/CP12.md`; `docs/logs/CP13.md`;
  `docs/research/AUDIT.md` section 3). There are no API keys, quotas or user
  accounts.

## Benchmarks

- **Every number is WSL2 on the development laptop** (Intel i5-10300H, 16GB
  host RAM): virtualized, with its own page-cache behaviour. There is no repeat
  on the Linux deployment instance (`docs/benchmarks/summary.md`;
  `docs/benchmarks/loadtest.md`).
- **The load tests are loopback, one run per rate, with no confidence
  intervals.** Differences under a few milliseconds are noise
  (`docs/benchmarks/loadtest.md`).
- **Monthly cost is TBD.** Actual cost needs a full billing month on the
  deployed stack, read from AWS Cost Explorer; staging currently runs on
  free-plan credits expiring 2027-01-13 inside a 10 USD/month budget alarm
  (README; `docs/budget.md`).

## Product

- **Informational only.** Not a medical device and not medical advice; the
  registry entry and a clinician decide what applies to a person
  (`docs/safety.md`).
- **The accessibility pass is automated plus manual review, not a full WCAG
  audit.** axe reported 0 violations across 8 scans after one `heading-order`
  fix; layout-dependent rules do not run in jsdom, contrast was checked by
  calculation, and no real screen-reader (NVDA/VoiceOver), browser zoom/reflow
  or reduced-motion pass has been done (`docs/logs/CP25-a11y.md`).
- **No demo video is published.** CP25 lists a recording as planned; no video or
  link to one exists in the tree (`docs/checkpoints.md`). The public deployment
  that exists is the staging stack (`docs/logs/CP12.md`).
